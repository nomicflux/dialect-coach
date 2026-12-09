use crate::services::connection::Connection;
use dialect_coach_shared::models::Dialect;
use dialect_coach_shared::tts::TtsRequest;
use dialect_coach_shared::{ClientMessage, Reply, SpeechAudio, StudyRequest};
use log::{error, info, warn};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::HtmlAudioElement;
use yew::Callback;

fn recognition_constructor(window: &web_sys::Window, name: &str) -> Option<js_sys::Function> {
    js_sys::Reflect::get(window, &JsValue::from_str(name))
        .ok()
        .and_then(|val| val.dyn_into::<js_sys::Function>().ok())
}

fn construct_recognition(constructor: &js_sys::Function) -> Option<web_sys::SpeechRecognition> {
    js_sys::Reflect::construct(constructor, &js_sys::Array::new())
        .ok()
        .and_then(|val| val.dyn_into::<web_sys::SpeechRecognition>().ok())
}

// Speech Recognition Service for Speech-to-Text
pub struct SpeechRecognitionService {
    recognition: web_sys::SpeechRecognition,
    is_listening: Rc<RefCell<bool>>,
}

impl SpeechRecognitionService {
    /// Create a new speech recognition service
    pub fn new(dialect: Dialect) -> Result<Self, String> {
        let language_code = dialect.language().code();
        let window = web_sys::window().ok_or("No window object available")?;

        // Try to get SpeechRecognition (webkit prefix for Safari)
        let recognition = if let Some(constructor) =
            recognition_constructor(&window, "SpeechRecognition")
        {
            // Standard API
            construct_recognition(&constructor).ok_or("Failed to construct SpeechRecognition")?
        } else if let Some(constructor) =
            recognition_constructor(&window, "webkitSpeechRecognition")
        {
            // WebKit prefixed API (Safari)
            construct_recognition(&constructor)
                .ok_or("Failed to construct webkitSpeechRecognition")?
        } else {
            return Err("SpeechRecognition API not supported in this browser".to_string());
        };

        // Configure recognition
        let _ = recognition.set_continuous(false);
        recognition.set_interim_results(true);
        recognition.set_lang(language_code);
        recognition.set_max_alternatives(1);

        Ok(Self {
            recognition,
            is_listening: Rc::new(RefCell::new(false)),
        })
    }

    /// Check if speech recognition is supported
    pub fn is_supported() -> bool {
        if let Some(window) = web_sys::window() {
            js_sys::Reflect::has(&window, &JsValue::from_str("SpeechRecognition")).unwrap_or(false)
                || js_sys::Reflect::has(&window, &JsValue::from_str("webkitSpeechRecognition"))
                    .unwrap_or(false)
        } else {
            false
        }
    }

    fn set_result_handler(
        &self,
        on_result: Callback<String>,
        on_interim: Option<Callback<String>>,
    ) {
        let result_closure =
            Closure::wrap(Box::new(move |event: web_sys::SpeechRecognitionEvent| {
                if let Some(results) = event.results() {
                    // Get the latest result
                    if let Some(result) = results.get(results.length() - 1)
                        && let Some(alternative) = result.get(0)
                    {
                        let transcript = alternative.transcript();

                        if result.is_final() {
                            info!("Final transcript: {}", transcript);
                            on_result.emit(transcript);
                        } else if let Some(interim_callback) = &on_interim {
                            info!("Interim transcript: {}", transcript);
                            interim_callback.emit(transcript);
                        }
                    }
                }
            }) as Box<dyn FnMut(_)>);
        self.recognition
            .set_onresult(Some(result_closure.as_ref().unchecked_ref()));
        result_closure.forget();
    }

    fn set_error_handler(&self, on_error: Option<Callback<String>>) {
        if let Some(error_callback) = on_error {
            let error_closure = Closure::wrap(Box::new(move |event: web_sys::Event| {
                // SpeechRecognitionErrorEvent doesn't exist in web-sys, use Event and extract type
                let error_msg = if let Some(error_event) = event.dyn_ref::<web_sys::Event>() {
                    format!("Speech recognition error: {:?}", error_event.type_())
                } else {
                    "Speech recognition error: unknown".to_string()
                };
                error!("{}", error_msg);
                error_callback.emit(error_msg);
            }) as Box<dyn FnMut(_)>);
            self.recognition
                .set_onerror(Some(error_closure.as_ref().unchecked_ref()));
            error_closure.forget();
        }
    }

    fn set_end_handler(&self, on_end: Option<Callback<()>>) {
        let is_listening_clone = self.is_listening.clone();
        let end_closure = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            info!("Speech recognition ended");
            *is_listening_clone.borrow_mut() = false;
            if let Some(callback) = &on_end {
                callback.emit(());
            }
        }) as Box<dyn FnMut(_)>);
        self.recognition
            .set_onend(Some(end_closure.as_ref().unchecked_ref()));
        end_closure.forget();
    }

    /// Start listening with callbacks
    pub fn start_listening(
        &mut self,
        on_result: Callback<String>,
        on_interim: Option<Callback<String>>,
        on_error: Option<Callback<String>>,
        on_end: Option<Callback<()>>,
    ) -> Result<(), String> {
        if *self.is_listening.borrow() {
            warn!("Already listening, ignoring start request");
            return Ok(());
        }

        info!("Starting speech recognition");
        *self.is_listening.borrow_mut() = true;

        // Set up result handler
        self.set_result_handler(on_result, on_interim);

        // Set up error handler
        self.set_error_handler(on_error);

        // Set up end handler
        self.set_end_handler(on_end);

        // Start recognition
        self.recognition
            .start()
            .map_err(|e| format!("Failed to start speech recognition: {:?}", e))?;

        Ok(())
    }

    /// Stop listening
    pub fn stop_listening(&mut self) {
        if *self.is_listening.borrow() {
            info!("Stopping speech recognition");
            self.recognition.stop();
            *self.is_listening.borrow_mut() = false;
        }
    }

    /// Abort listening immediately
    pub fn abort_listening(&mut self) {
        if *self.is_listening.borrow() {
            info!("Aborting speech recognition");
            self.recognition.abort();
            *self.is_listening.borrow_mut() = false;
        }
    }

    /// Check if currently listening
    pub fn is_listening(&self) -> bool {
        *self.is_listening.borrow()
    }

    /// Change the recognition language
    pub fn set_language(&mut self, dialect: Dialect) {
        let language_code = dialect.language().code();
        info!(
            "Changing speech recognition language to: {} ({})",
            dialect.name(),
            language_code
        );
        self.recognition.set_lang(language_code);
    }
}

/// Cloud TTS Service - synthesizes speech on the backend over the connection
pub struct CloudTtsService {
    connection: Connection,
    audio_element: Option<HtmlAudioElement>,
}

impl CloudTtsService {
    /// Create a new cloud TTS service
    pub fn new(connection: Connection) -> Self {
        // Create an audio element for playback
        let audio_element = HtmlAudioElement::new().ok();

        Self {
            connection,
            audio_element,
        }
    }

    /// Synthesize and play speech using backend TTS
    pub async fn speak(
        &self,
        user_id: uuid::Uuid,
        text: &str,
        dialect: Dialect,
    ) -> Result<(), String> {
        if text.is_empty() {
            return Err("Cannot speak empty text".to_string());
        }
        info!("Synthesizing speech with backend TTS: {}", text);
        let request = TtsRequest::new(user_id, text.to_string(), dialect).with_rate(1.0);
        let study = ClientMessage::Study(StudyRequest::Synthesize(request));
        let reply = self.connection.request(study).await;
        let audio = spoken(reply.map_err(|e| e.to_string())?)?;
        info!(
            "Received {} ms of audio from backend TTS",
            audio.duration_ms
        );
        self.play_audio_base64(&audio.audio_base64).await
    }

    /// Play base64-encoded MP3 audio
    async fn play_audio_base64(&self, audio_base64: &str) -> Result<(), String> {
        if let Some(audio) = &self.audio_element {
            // Convert base64 to data URL
            let data_url = format!("data:audio/mp3;base64,{}", audio_base64);
            audio.set_src(&data_url);

            // Play the audio
            let play_promise = audio
                .play()
                .map_err(|e| format!("Failed to play audio: {:?}", e))?;

            // Wait for playback to complete (convert promise to future)
            wasm_bindgen_futures::JsFuture::from(play_promise)
                .await
                .map_err(|e| format!("Audio playback failed: {:?}", e))?;

            info!("Audio playback started successfully");
            Ok(())
        } else {
            Err("Audio element not available".to_string())
        }
    }

    /// Stop playback immediately
    pub fn stop(&self) {
        if let Some(audio) = &self.audio_element {
            audio.pause().ok();
            audio.set_current_time(0.0);
            info!("Stopped TTS playback");
        }
    }

    /// Check if currently playing
    pub fn is_playing(&self) -> bool {
        if let Some(audio) = &self.audio_element {
            !audio.paused()
        } else {
            false
        }
    }
}

fn spoken(reply: Reply) -> Result<SpeechAudio, String> {
    match reply {
        Reply::Speech(result) => result,
        other => unreachable!(
            "a synthesize request is answered with Speech, got {:?}",
            other
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_spoken_returns_audio_or_the_backend_error() {
        let audio = SpeechAudio {
            audio_base64: "SUQz".to_string(),
            duration_ms: 1200,
        };
        assert_eq!(
            spoken(Reply::Speech(Ok(audio))).unwrap().audio_base64,
            "SUQz"
        );
        let refused = spoken(Reply::Speech(Err("TTS rate limit exceeded".to_string())));
        assert_eq!(refused.unwrap_err(), "TTS rate limit exceeded");
    }
}
