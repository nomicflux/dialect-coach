# Developer Guide

Dialect Coach is a language-learning app: you chat with a coach that speaks a chosen dialect,
corrects you, explains phrases and builds study material from the conversation. It is written in
Rust from end to end: an Axum server, a Yew (WebAssembly) web app, and a shared crate of types the
two exchange.

To run your own copy, follow [SETUP.md](SETUP.md). This guide is for changing the code.

## Repository layout

| Path | What it is |
|---|---|
| `shared/` | Types and logic used by both server and web app: dialects and languages (`models/dialect.rs`, `models/language.rs`), the WebSocket protocol (`models/protocol.rs`), user state, learning items, plans, activities, usage stats, and the configuration loader (`config.rs`). |
| `backend/` | The Axum server (`src/main.rs`, `src/startup.rs`), its AI services (`src/agent_service/`), persistence (`src/persistence/`), Qdrant retrieval (`src/qdrant_service.rs`), embeddings (`src/embedding_service.rs`), text-to-speech (`src/tts_service/`, `src/tts_handler.rs`), the `/admin` page and the `admin` CLI (`src/bin/admin.rs`). |
| `frontend/` | The Yew web app, built with Trunk: components in `src/components/`, application state in `src/app/`, the WebSocket connection and other services in `src/services/`. |
| `corpus-processor/` | A command-line tool that turns dialect text into tagged, embedded records and uploads them to Qdrant. It is outside the Cargo workspace and builds from its own folder. |
| `config/` | `config.yaml`, the committed settings, and `local.yaml`, this machine's uncommitted overrides. |
| `bin/` | `startup` (build and run the stack), `setup-model`, `setup-env` and `load-corpus`. |
| `docker/`, `docker-bake.hcl`, `docker-compose*.yml`, `*/Dockerfile` | Image builds and the Compose stack. |

## How a chat turn works

1. The web app keeps one WebSocket connection to `/ws` (`frontend/src/services/connection.rs`).
   Every request is a `ClientEnvelope { id, body }` (`shared/src/models/protocol.rs`); the server
   answers each with `ServerMessage::Reply { id, body }`, and also pushes `UsageStats` and a
   periodic `Heartbeat`. Requests made while the socket is down are queued and sent when it
   reopens.
2. `backend/src/websocket.rs` dispatches by `ClientMessage`: `Account` (sign-in, account creation,
   session checks), `SaveUserState`, `Chat` (answered one at a time, in order) and `Study`
   (translation, grammar, enrichment, plans, activities and speech, each in its own task).
3. A chat message goes to `websocket/agents.rs` and on to `AgentService::generate_response`
   (`backend/src/agent_service.rs`), which runs the response pipeline in
   `agent_service/response/`:
   - **Retrieval** (`response/retrieval.rs`): when Qdrant is enabled and the dialect has a corpus,
     the message and recent context are embedded, keywords are extracted, and Qdrant is searched
     with and without the requested formality. With Qdrant disabled, or for a dialect without a
     corpus, there are no examples and the reply is written without them.
   - **Reply**: the response channel writes the coach's answer, with the retrieved examples
     placed in the conversation (`response/examples.rs`).
   - **Learning, translation and pronunciation** run alongside or after the reply, according to
     the teaching mode, and their results travel back in the same `Message`.
4. The web app applies the reply to the user's state and saves the state back over the same
   connection (`SaveUserState`), guarded so that two tabs cannot overwrite each other's edits.

## Configuration

Settings live in `config/config.yaml`. `shared::config::load_config` reads it and lays
`config/local.yaml` over it when that file exists: mappings merge key by key, and any other value
in `local.yaml` replaces the one in `config.yaml`. The backend and the `admin` CLI read
configuration this way. Docker mounts the whole `config/` folder into the backend container at
`/app/config`. The corpus processor is a separate tool with its own configuration (see "Corpus and
embeddings").

- `qdrant.enabled`: corpus retrieval. When false, `AgentService.qdrant` is `None` and no Qdrant
  settings are needed.
- `tts.eleven_labs.enabled`: text-to-speech. When false, the `/api/tts` routes and `Synthesize`
  requests report the service unavailable.
- `llm.providers` names the model providers (driver `openai`, `anthropic` or `ollama`, a default
  model, an optional `base_url` and `api_key_env`). `llm.channels` assigns each task a provider
  and, optionally, its own model and reasoning settings. The channels are `response`, `learning`,
  `analysis`, `pronunciation`, `planning`, `ocr` (inherits `planning` unless it names a provider),
  and `keywords`. Resolution is in
  `LlmConfig::resolve_channel`.
- `rate_limits` sets each user's call, token and character allowances over a rolling window.

Secrets are environment variables, read from `.env` (which Docker Compose passes to the backend).
`.env.example` lists every variable the code reads. A hosted channel takes its key from
`<CHANNEL>_API_KEY` if set, otherwise from its provider's `OPENAI_API_KEY` or `ANTHROPIC_API_KEY`.
`config.ollama.yaml` and `docker-compose.ollama.yml` run every channel on a local Ollama model;
see the README.

## Persistence and accounts

`persistence::create_persistence` uses PostgreSQL when `DATABASE_URL` is set (Docker Compose sets
it from the `POSTGRES_*` variables) and a Sled file database at `persistence.db_path` otherwise.
`backend/sql/init.sql` creates the PostgreSQL tables. The `UserPersistence` trait
(`persistence/mod.rs`) covers user state, accounts, usage stats and invite codes; `in_memory.rs`
implements it for tests.

Accounts are created only with an invite code (`auth_service.rs`, `InviteCodeAuthService`).
Passwords are stored as bcrypt hashes, and sessions are JWTs signed with `JWT_SECRET`
(`crypto/`). Invite codes are made through `/admin/api/invites`, authorised by `ADMIN_TOKEN`:
either from the `/admin` page or with the CLI inside the backend container,

```sh
docker compose exec backend admin generate-invite [--expires-days N] [--admin]
docker compose exec backend admin list-invites
docker compose exec backend admin delete-invite <code>
```

## Corpus and embeddings

Embeddings come from `intfloat/multilingual-e5-base` (768 dimensions), loaded from
`backend/vendor/` by `embedding_service/model.rs`; the corpus processor loads the same files, so
stored and query vectors match. `bin/setup-model` downloads them at a fixed revision.

The Qdrant collection is `dialect_documents_v2`, with named vectors `content`, `context` and
`keyword`, keyword indexes on `dialect` and `formality`, and payload fields for the text, dialect
and tags. The corpus processor builds it:

```sh
cd corpus-processor
cargo run -- process --language spanish \
  --dialect spanish_argentinian --input <text file or folder> --output processed
cargo run -- upload --input processed/spanish_argentinian_enriched.jsonl
cargo run -- list      # language and dialect IDs
cargo run -- status    # points per dialect
```

The processor's settings are its own, separate from the app's: `corpus-processor/config/config.yaml`
holds the `llm` providers and the `corpus` channel, and an uncommitted
`corpus-processor/config/local.yaml` beside it overrides them, merged the same way as the app's
`local.yaml`. `--config` chooses another file (for example `config.corpus.ollama.yaml`).

`process` splits the text into chunks, has the `corpus` channel tag each one (formality, intent,
emotion, topics, keywords and the turns that might precede it), drops chunks marked unsafe or not
in the target dialect, and embeds the rest. Input is `.txt` (one entry per line), `.csv`, `.tsv` or
`.json`. `bin/load-corpus` runs `process` and `upload` together. Only dialects for which
`has_corpus` (`shared/src/models/dialect.rs`) returns true are searched.

## Text-to-speech

`tts_service/eleven_labs_tts_provider.rs` calls ElevenLabs with the voice given for the dialect in
`get_tts_voices` (`shared/src/models/dialect.rs`), using `ELEVEN_LABS_API_KEY`. `TtsService`
caches results, and `tts_handler.rs` applies each user's TTS rate limits and records usage.

## Building and running

The app runs as the Docker Compose stack: frontend (nginx) on <http://localhost:8080>, backend on
<http://localhost:3000>, and PostgreSQL. Qdrant is not part of the stack: the backend connects to
the Qdrant at `QDRANT_URL` when `qdrant.enabled` is true.
`bin/startup` builds every image (`docker buildx bake`, targets in `docker-bake.hcl`) and starts
the stack. The stack runs prebuilt images, so a code change reaches it only through a rebuilt
image:

```sh
docker buildx bake backend && docker compose up -d backend     # or frontend
```

A change to `config/` or `.env` needs only `docker compose up -d --force-recreate backend`.

Outside Docker, `cargo run --bin backend` (from the repository root) and
`cd frontend && trunk serve` run the same two parts on the same ports.

## Testing and linting

```sh
cargo test                            # shared, backend and frontend
cd corpus-processor && cargo test     # the corpus processor
cargo clippy --all-targets --all-features
cd corpus-processor && cargo clippy --all-targets --all-features
cargo fmt
```

Clippy must report no warnings. `clippy.toml` limits functions to 25 lines, and every crate
enables the `too_many_lines` lint. Integration tests live in `backend/tests/` and
`corpus-processor/tests/`. They run the real services against local fakes of the model providers
and Qdrant.

## Adding a dialect

Dialects are the `Dialect` enum and its per-language lists in `shared/src/models/dialect.rs`;
languages are `Language` in `models/language.rs`. A dialect's voice comes from `get_tts_voices` and
its corpus examples from `has_corpus`, both in `dialect.rs`. The commits that added Vietnamese and
Thai (`git log --grep "complete" --oneline`, "Phase 1 (Vietnamese)" and "Phase 2 (Thai)") show
every file a new language touches.
