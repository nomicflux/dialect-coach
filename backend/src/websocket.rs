mod activity;
mod agents;
mod errors;
pub(crate) mod registry;
mod send;
mod user;
mod user_state;

use std::future::Future;

use axum::{
    extract::{
        State,
        ws::{Message as WsMessage, WebSocket, WebSocketUpgrade},
    },
    response::Response,
};
use dialect_coach_shared::tts::TtsRequest;
use dialect_coach_shared::{
    AccountRequest, ClientEnvelope, ClientMessage, Reply, SaveGuard, SaveOutcome, ServerMessage,
    SignInResult, SpeechAudio, StudyRequest, UsageStats, UserState,
};
use futures_util::{Sink, SinkExt, StreamExt, stream::SplitStream};
use std::time::Duration;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::time::{self, Instant};
use uuid::Uuid;

use crate::{
    AppState, enrichment_handler, grammar_handler, planning_handler, translation_handler,
    tts_handler,
};

type Tx = UnboundedSender<String>;

/// How often the server proves the connection is alive; the client gives up after 15 s.
const HEARTBEAT_PERIOD: Duration = Duration::from_secs(5);

pub async fn websocket_handler(State(state): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let connection_id = Uuid::new_v4();
    tracing::info!("WebSocket connection established: {}", connection_id);
    let (sink, stream) = socket.split();
    let (tx, rx) = mpsc::unbounded_channel();
    let chat = spawn_chat_worker(state.clone(), tx.clone());
    tokio::select! {
        _ = forward(sink, rx) => {}
        _ = receive(stream, &state, &tx, &chat) => {}
    }
    registry::release(&mut *state.connections.lock().await, &tx);
    tracing::info!("WebSocket connection closed: {}", connection_id);
}

/// Write every outgoing message to the socket, and a heartbeat each period, until a
/// write fails.
async fn forward<S>(mut sink: S, mut rx: UnboundedReceiver<String>)
where
    S: Sink<WsMessage> + Unpin,
{
    let mut heartbeat = time::interval_at(Instant::now() + HEARTBEAT_PERIOD, HEARTBEAT_PERIOD);
    loop {
        let text = tokio::select! {
            outgoing = rx.recv() => match outgoing {
                Some(text) => text,
                None => break,
            },
            _ = heartbeat.tick() => heartbeat_text(),
        };
        if sink.send(WsMessage::Text(text.into())).await.is_err() {
            tracing::info!("WebSocket write failed; closing connection");
            break;
        }
    }
}

fn heartbeat_text() -> String {
    serde_json::to_string(&ServerMessage::Heartbeat).expect("protocol messages serialize")
}

async fn receive(
    mut stream: SplitStream<WebSocket>,
    state: &AppState,
    tx: &Tx,
    chat: &UnboundedSender<ClientEnvelope>,
) {
    while let Some(Ok(message)) = stream.next().await {
        if let WsMessage::Text(text) = message {
            match serde_json::from_str::<ClientEnvelope>(&text) {
                Ok(envelope) => dispatch(envelope, state, tx, chat).await,
                Err(e) => tracing::error!("Unparseable client message: {}", e),
            }
        }
    }
}

/// Coach requests go to the sequential chat worker, which keeps their replies in order.
/// Study aids each run in their own task. Everything else is answered here, one at a
/// time, so saves apply in the order sent.
async fn dispatch(
    envelope: ClientEnvelope,
    state: &AppState,
    tx: &Tx,
    chat: &UnboundedSender<ClientEnvelope>,
) {
    match envelope.body {
        ClientMessage::Chat(_) => chat
            .send(envelope)
            .expect("chat worker runs while its connection is open"),
        ClientMessage::Study(_) => {
            tokio::spawn(respond(envelope, state.clone(), tx.clone()));
        }
        _ => respond(envelope, state.clone(), tx.clone()).await,
    }
}

fn spawn_chat_worker(state: AppState, tx: Tx) -> UnboundedSender<ClientEnvelope> {
    let (chat, mut queue) = mpsc::unbounded_channel::<ClientEnvelope>();
    tokio::spawn(async move {
        while let Some(envelope) = queue.recv().await {
            respond(envelope, state.clone(), tx.clone()).await;
        }
    });
    chat
}

async fn respond(ClientEnvelope { id, body }: ClientEnvelope, state: AppState, tx: Tx) {
    let reply = run_supervised(answer(body, state, tx.clone())).await;
    send::send(&tx, &ServerMessage::Reply { id, body: reply });
}

/// Run a request in its own task so a panic becomes a `Failed` reply instead of no reply.
async fn run_supervised(request: impl Future<Output = Reply> + Send + 'static) -> Reply {
    tokio::spawn(request).await.unwrap_or_else(|e| {
        tracing::error!("Request task failed: {}", e);
        Reply::Failed("internal error".to_string())
    })
}

const NOT_SIGNED_IN: &str = "not signed in as this user";

/// Run `save` only when the connection is signed in as the account it saves;
/// otherwise nothing is read or written.
async fn save_if_bound(
    bound: bool,
    save: impl Future<Output = Result<SaveOutcome, String>>,
) -> Result<SaveOutcome, String> {
    if !bound {
        return Err(NOT_SIGNED_IN.to_string());
    }
    save.await
}

async fn save_state(state: &AppState, tx: &Tx, saved: UserState, guard: &SaveGuard) -> Reply {
    let bound = registry::is_bound(&*state.connections.lock().await, tx, saved.user_id);
    let saving = user_state::save(state, saved, guard);
    Reply::UserStateSaved(save_if_bound(bound, saving).await)
}

async fn answer(body: ClientMessage, state: AppState, tx: Tx) -> Reply {
    match body {
        ClientMessage::Account(request) => account(request, &state, &tx).await,
        ClientMessage::SaveUserState {
            state: saved,
            guard,
        } => save_state(&state, &tx, *saved, &guard).await,
        ClientMessage::Chat(request) => match agents::answer(&state, request).await {
            Ok(message) => Reply::Chat(Box::new(message)),
            Err(error) => Reply::Failed(error),
        },
        ClientMessage::Study(request) => study(request, &state).await,
    }
}

async fn study(request: StudyRequest, state: &AppState) -> Reply {
    match request {
        StudyRequest::GenerateActivity(r) => {
            Reply::ActivityGenerated(activity::generate(state, *r).await)
        }
        StudyRequest::EvaluateActivity(r) => {
            Reply::ActivityEvaluated(activity::evaluate(state, *r).await)
        }
        StudyRequest::Translate(r) => {
            Reply::Translated(translation_handler::translate(state, r).await)
        }
        StudyRequest::Grammar(r) => Reply::Grammar(grammar_handler::explain(state, r).await),
        StudyRequest::Enrich(r) => Reply::Enriched(enrichment_handler::enrich(state, r).await),
        StudyRequest::GeneratePlan(r) => {
            Reply::Plan(planning_handler::generate_plan(&state.planning_generator, r).await)
        }
        StudyRequest::Synthesize(r) => Reply::Speech(synthesize(state, r).await),
    }
}

async fn synthesize(state: &AppState, request: TtsRequest) -> Result<SpeechAudio, String> {
    match &state.tts {
        Some(tts) => tts_handler::synthesize(tts, request).await,
        None => Err("TTS service unavailable".to_string()),
    }
}

async fn account(request: AccountRequest, state: &AppState, tx: &Tx) -> Reply {
    match request {
        AccountRequest::SignIn { username, password } => {
            signed_in(state, tx, user::sign_in(state, username, password).await).await
        }
        AccountRequest::CreateUser(new_user) => {
            signed_in(state, tx, user::create_user(state, *new_user).await).await
        }
        AccountRequest::ValidateSession { token } => {
            signed_in(state, tx, user::validate_session(state, &token).await).await
        }
        AccountRequest::Reattach { token } => {
            reattached(state, tx, user::reattach(state, &token).await).await
        }
    }
}

/// A successful sign-in registers this connection for the user's usage pushes.
async fn signed_in(state: &AppState, tx: &Tx, result: SignInResult) -> Reply {
    if let Ok((user, _, _, _)) = &result {
        registry::bind(&mut *state.connections.lock().await, tx, user.id);
    }
    Reply::SignedIn(Box::new(result))
}

async fn reattached(
    state: &AppState,
    tx: &Tx,
    result: Result<(Uuid, String, UsageStats), String>,
) -> Reply {
    let renewed = match result {
        Ok((user_id, token, usage_stats)) => {
            registry::bind(&mut *state.connections.lock().await, tx, user_id);
            Ok((token, usage_stats))
        }
        Err(e) => Err(e),
    };
    Reply::Reattached(renewed)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn embed_for_sixteen_seconds_then_reply(
        embeddings: crate::embedding_service::EmbeddingService,
        tx: UnboundedSender<String>,
        id: Uuid,
        started: Instant,
    ) {
        // Keep generation busy beyond the frontend's 15-second watchdog.
        while started.elapsed() < Duration::from_secs(16) {
            embeddings
                .embed_text("¿Hay parques cerca del departamento?")
                .await
                .unwrap();
        }
        send::send(
            &tx,
            &ServerMessage::Reply {
                id,
                body: Reply::Failed("test reply after embedding".to_string()),
            },
        );
    }

    fn assert_last_frame_is_reply(written: &[(Instant, WsMessage)], id: Uuid) {
        let (_, WsMessage::Text(last)) = written.last().expect("reply delivered") else {
            panic!("expected text frame")
        };
        assert!(
            matches!(serde_json::from_str::<ServerMessage>(last).unwrap(), ServerMessage::Reply { id: reply_id, .. } if reply_id == id)
        );
    }

    fn assert_heartbeats_precede_reply(
        written: &[(Instant, WsMessage)],
        started: Instant,
        id: Uuid,
    ) {
        let mut previous = started;
        let mut heartbeats = 0;
        for (received, frame) in written {
            assert!(
                *received - previous < Duration::from_secs(15),
                "heartbeat watchdog would expire"
            );
            previous = *received;
            let WsMessage::Text(text) = frame else {
                panic!("expected text frame")
            };
            match serde_json::from_str::<ServerMessage>(text).unwrap() {
                ServerMessage::Heartbeat => heartbeats += 1,
                ServerMessage::Reply { id: reply_id, .. } => {
                    assert_eq!(reply_id, id);
                    assert!(heartbeats >= 3, "heartbeats must arrive before the reply");
                }
                other => panic!("unexpected frame: {other:?}"),
            }
        }
        assert_last_frame_is_reply(written, id);
    }

    // A single async worker makes blocking the networking runtime observable.
    // Exercise the real embedding boundary, not an async sleep or a test worker.
    #[tokio::test(flavor = "current_thread")]
    async fn test_heartbeats_continue_during_embedding_and_reply_arrives_afterward() {
        let embeddings = crate::embedding_service::EmbeddingService::new().unwrap();
        let (tx, rx) = mpsc::unbounded_channel();
        let id = Uuid::new_v4();
        let started = Instant::now();
        let request = embed_for_sixteen_seconds_then_reply(embeddings, tx, id, started);
        let mut written = Vec::new();
        let sink = futures_util::sink::unfold(&mut written, |written, message| {
            written.push((Instant::now(), message));
            std::future::ready(Ok::<_, std::convert::Infallible>(written))
        });
        tokio::join!(request, forward(sink, rx));

        assert_heartbeats_precede_reply(&written, started, id);
    }

    #[tokio::test]
    async fn test_forward_writes_messages_in_order_until_channel_closes() {
        let (tx, rx) = mpsc::unbounded_channel();
        tx.send("first".to_string()).unwrap();
        tx.send("second".to_string()).unwrap();
        drop(tx);
        let mut written: Vec<WsMessage> = Vec::new();

        forward(&mut written, rx).await;

        let expected = [
            WsMessage::Text("first".into()),
            WsMessage::Text("second".into()),
        ];
        assert_eq!(written, expected);
    }

    #[tokio::test(start_paused = true)]
    async fn test_forward_sends_a_heartbeat_each_period_while_idle() {
        let (_tx, rx) = mpsc::unbounded_channel::<String>();
        let mut written: Vec<WsMessage> = Vec::new();
        let idle = HEARTBEAT_PERIOD * 2 + HEARTBEAT_PERIOD / 2;

        let open = time::timeout(idle, forward(&mut written, rx)).await;

        open.expect_err("forward runs while the channel is open");
        assert_eq!(written.len(), 2);
        for message in written {
            let WsMessage::Text(text) = message else {
                panic!("heartbeats are text frames, got {:?}", message);
            };
            let parsed: ServerMessage = serde_json::from_str(text.as_str()).unwrap();
            assert!(matches!(parsed, ServerMessage::Heartbeat));
        }
    }

    #[tokio::test]
    async fn test_run_supervised_returns_the_reply() {
        let saved = SaveOutcome::Saved { revision: 1 };
        let reply = run_supervised(async { Reply::UserStateSaved(Ok(saved)) }).await;
        assert!(matches!(
            reply,
            Reply::UserStateSaved(Ok(SaveOutcome::Saved { revision: 1 }))
        ));
    }

    #[tokio::test]
    async fn test_run_supervised_turns_panic_into_failed_reply() {
        let reply = run_supervised(async { panic!("request blew up") }).await;
        assert!(matches!(reply, Reply::Failed(e) if e == "internal error"));
    }

    #[tokio::test]
    async fn test_save_for_an_account_the_connection_is_not_signed_in_as_is_refused_untouched() {
        let touched = std::sync::atomic::AtomicBool::new(false);
        let saving = async {
            touched.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(SaveOutcome::Saved { revision: 1 })
        };
        let outcome = save_if_bound(false, saving).await;
        assert_eq!(outcome, Err(NOT_SIGNED_IN.to_string()));
        assert!(!touched.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[tokio::test]
    async fn test_save_for_the_signed_in_account_runs() {
        let saving = async { Ok(SaveOutcome::Saved { revision: 2 }) };
        let outcome = save_if_bound(true, saving).await;
        assert_eq!(outcome, Ok(SaveOutcome::Saved { revision: 2 }));
    }
}
