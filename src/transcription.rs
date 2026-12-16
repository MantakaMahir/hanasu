use crate::chatgpt::{self, Credentials};
use crate::cleanup;
use crate::local::{self, CatalogModel};
use crate::settings::{CustomEndpoint, LANGUAGES};
use crate::textmodel;
use reqwest::blocking::multipart::{Form, Part};
use reqwest::blocking::{Client, ClientBuilder, RequestBuilder, Response};
use reqwest::header::RETRY_AFTER;
use reqwest::redirect::Policy;
use reqwest::{StatusCode, Url};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::Read;
use std::net::SocketAddr;
use std::time::{Duration, Instant, SystemTime};
use zeroize::Zeroizing;

const MAX_RESPONSE_BYTES: u64 = 256 * 1024;
pub(crate) const RATE_LIMITED: &str =
    "The transcription service is rate-limiting requests. Try again shortly.";
const INVALID_TRANSCRIPT: &str = "The transcription service returned an invalid transcript.";

pub enum Source {
    Custom {
        endpoint: CustomEndpoint,
        key: Option<Zeroizing<String>>,
    },
    ChatGpt,
    Local(&'static CatalogModel),
}

/// What runs text instructions, such as cleanup: an OpenAI-compatible chat endpoint
/// or a text model on this computer. `App::text_backend()` builds it from the settings.
pub enum TextBackend {
    Endpoint {
        url: Url,
        model: String,
        key: Option<Zeroizing<String>>,
    },
    OnDevice(&'static CatalogModel),
}

impl TextBackend {
    /// How long a dictation waits for cleanup before keeping the original transcript.
    /// A model on the CPU is slower than a hosted one, so it gets more time.
    pub fn cleanup_limit(&self) -> Duration {
        match self {
            Self::Endpoint { .. } => Duration::from_secs(8),
            Self::OnDevice(_) => Duration::from_secs(30),
        }
    }
}

pub struct PostProcess {
    pub backend: TextBackend,
    pub instructions: String,
}

impl Source {
    pub fn destination(&self) -> &str {
        match self {
            Self::Custom { endpoint, .. } => &endpoint.url,
            Self::ChatGpt => chatgpt::TRANSCRIPTION_URL,
            Self::Local(_) => local::DESTINATION,
        }
    }
}

pub struct TranscriptionClient {
    https: Client,
    local_http: Client,
    retry_at: HashMap<String, Instant>,
    request_timeout: Option<Duration>,
}

impl TranscriptionClient {
    pub fn new() -> Result<Self, &'static str> {
        let error = "Couldn't initialize the transcription connection.";
        let https = client_builder()
            .https_only(true)
            .build()
            .map_err(|_| error)?;
        let local_http = client_builder()
            .no_proxy()
            .resolve_to_addrs(
                "localhost",
                &[
                    SocketAddr::from(([127, 0, 0, 1], 0)),
                    SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, 0)),
                ],
            )
            .build()
            .map_err(|_| error)?;
        Ok(Self {
            https,
            local_http,
            retry_at: HashMap::new(),
            request_timeout: None,
        })
    }

    /// Gives each upload longer than a dictation needs, for the larger chunks of a file.
    pub fn with_request_timeout(mut self, timeout: Duration) -> Self {
        self.request_timeout = Some(timeout);
        self
    }

    pub fn ready(&mut self, url: &str) -> Result<(), &'static str> {
        let now = Instant::now();
        self.retry_at.retain(|_, until| *until > now);
        if self.retry_at.contains_key(url) {
            return Err(RATE_LIMITED);
        }
        Ok(())
    }

    pub fn transcribe(
        &mut self,
        source: &Source,
        wav: Vec<u8>,
        keywords: &[String],
    ) -> Result<Option<String>, &'static str> {
        self.transcribe_with_languages(source, wav, keywords, &[])
    }

    pub fn transcribe_with_languages(
        &mut self,
        source: &Source,
        wav: Vec<u8>,
        keywords: &[String],
        languages: &[String],
    ) -> Result<Option<String>, &'static str> {
        self.ready(source.destination())?;
        match source {
            Source::Custom { endpoint, key } => self.transcribe_custom(
                endpoint,
                key.as_ref().map(|key| key.as_str()),
                wav,
                keywords,
                languages,
            ),
            Source::ChatGpt => self.transcribe_chatgpt(wav, keywords),
            Source::Local(model) => local::transcribe(model, &wav, keywords, languages),
        }
    }

    fn transcribe_custom(
        &mut self,
        endpoint: &CustomEndpoint,
        key: Option<&str>,
        wav: Vec<u8>,
        keywords: &[String],
        languages: &[String],
    ) -> Result<Option<String>, &'static str> {
        let url = endpoint.parsed_url()?;
        let mut form = audio_form(wav)?.text("model", endpoint.model.clone());
        let mut prompt = keywords.join(", ");
        match languages {
            [language] if language.len() == 2 => form = form.text("language", language.clone()),
            [] => {}
            _ => {
                let names = LANGUAGES
                    .iter()
                    .filter(|(code, _)| languages.iter().any(|language| language == code))
                    .map(|(_, name)| *name)
                    .collect::<Vec<_>>()
                    .join(", ");
                if !prompt.is_empty() {
                    prompt.push_str(". ");
                }
                prompt.push_str(&format!("Preferred languages: {names}. Transcribe in the original languages without translating."));
            }
        }
        if !prompt.is_empty() {
            form = form.text("prompt", prompt);
        }
        let mut request = self.client(&url).post(url).multipart(form);
        if let Some(timeout) = self.request_timeout {
            request = request.timeout(timeout);
        }
        if let Some(key) = key {
            request = request.bearer_auth(key);
        }
        let response = request.send().map_err(network_error)?;
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            self.back_off(&endpoint.url, &response);
            return Err(RATE_LIMITED);
        }
        if response.status().is_success() {
            return transcript(response);
        }
        Err(custom_error(response))
    }

    fn transcribe_chatgpt(
        &mut self,
        wav: Vec<u8>,
        keywords: &[String],
    ) -> Result<Option<String>, &'static str> {
        let credentials = chatgpt::credentials(false).map_err(chatgpt::SetupError::message)?;
        let mut response = self
            .chatgpt_request(&credentials, wav.clone(), keywords)?
            .send()
            .map_err(network_error)?;
        if response.status() == StatusCode::UNAUTHORIZED {
            drop(response);
            let refreshed = chatgpt::credentials(true).map_err(chatgpt::SetupError::message)?;
            if refreshed.workspace_id != credentials.workspace_id {
                return Err("The ChatGPT workspace changed. Try another recording.");
            }
            if *refreshed.token == *credentials.token {
                return Err(chatgpt::SIGN_IN);
            }
            response = self
                .chatgpt_request(&refreshed, wav, keywords)?
                .send()
                .map_err(network_error)?;
        }
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            self.back_off(chatgpt::TRANSCRIPTION_URL, &response);
            return Err(RATE_LIMITED);
        }
        if response.status().is_success() {
            return transcript(response);
        }
        Err(match response.status().as_u16() {
            401 => chatgpt::SIGN_IN,
            403 | 404 | 410 => {
                "ChatGPT transcription is unavailable. Try an OpenAI-compatible endpoint."
            }
            413 => "ChatGPT rejected the audio size. Try a shorter recording.",
            500..=599 => "ChatGPT transcription is temporarily unavailable. Try again shortly.",
            _ => "ChatGPT returned an unexpected response to the transcription request.",
        })
    }

    fn chatgpt_request(
        &self,
        credentials: &Credentials,
        wav: Vec<u8>,
        keywords: &[String],
    ) -> Result<RequestBuilder, &'static str> {
        let mut form = audio_form(wav)?;
        // The ChatGPT route accepts dictionary hints as repeated multipart fields.
        for keyword in keywords {
            form = form.text("keywords[]", keyword.clone());
        }
        let request = self
            .https
            .post(chatgpt::TRANSCRIPTION_URL)
            .bearer_auth(credentials.token.as_str())
            .header("ChatGPT-Account-Id", &credentials.workspace_id)
            .multipart(form);
        Ok(match self.request_timeout {
            Some(timeout) => request.timeout(timeout),
            None => request,
        })
    }

    /// Cleans up a transcript with the configured backend. `None` keeps the original:
    /// when cleanup fails, times out, or returns something empty or far off in length.
    pub fn clean_up(&self, cleanup: &PostProcess, text: &str) -> Option<String> {
        let prompt = cleanup::system_prompt(&cleanup.instructions);
        let limit = cleanup.backend.cleanup_limit();
        let cleaned = self.run_text(&cleanup.backend, &prompt, text, limit).ok()?;
        cleanup::plausible(text, &cleaned).then_some(cleaned)
    }

    /// Runs `instructions` (the system message) over `text` (the user message) with
    /// `backend` and returns the model's answer, giving up after `limit`. The answer is
    /// not checked against the input; callers decide what is plausible.
    pub fn run_text(
        &self,
        backend: &TextBackend,
        instructions: &str,
        text: &str,
        limit: Duration,
    ) -> Result<String, &'static str> {
        let (url, model, key) = match backend {
            TextBackend::OnDevice(model) => {
                return textmodel::generate(model, instructions, text, limit);
            }
            TextBackend::Endpoint { url, model, key } => (url, model, key),
        };
        let mut request = self
            .client(url)
            .post(url.clone())
            .timeout(limit)
            .json(&serde_json::json!({
                "model": model,
                "stream": false,
                "messages": [
                    {"role": "system", "content": instructions},
                    {"role": "user", "content": text}
                ]
            }));
        if let Some(key) = key {
            request = request.bearer_auth(key.as_str());
        }
        let response = request.send().map_err(|error| {
            if error.is_timeout() {
                "The text endpoint took too long to answer."
            } else {
                "Couldn't reach the text endpoint. Check its URL in Styles."
            }
        })?;
        if !response.status().is_success() {
            return Err("The text endpoint returned an error. Check its URL, model, and key in Styles.");
        }
        let invalid = "The text endpoint returned an invalid answer.";
        let body: CleanupResult = json_body(response).map_err(|_| invalid)?;
        let choice = body.choices.into_iter().next().ok_or(invalid)?;
        if choice
            .finish_reason
            .as_deref()
            .is_some_and(|reason| reason != "stop")
        {
            return Err("The text endpoint's answer was cut off.");
        }
        let text = choice.message.content.ok_or(invalid)?;
        if text.contains('\0') {
            return Err(invalid);
        }
        Ok(text)
    }

    fn client(&self, url: &Url) -> &Client {
        if url.scheme() == "http" {
            &self.local_http
        } else {
            &self.https
        }
    }

    fn back_off(&mut self, url: &str, response: &Response) {
        self.retry_at
            .insert(url.into(), Instant::now() + retry_delay(response));
    }
}

fn client_builder() -> ClientBuilder {
    Client::builder()
        .user_agent(concat!(
            env!("CARGO_PKG_NAME"),
            "/",
            env!("CARGO_PKG_VERSION")
        ))
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(20))
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
}

fn audio_form(wav: Vec<u8>) -> Result<Form, &'static str> {
    let file = Part::bytes(wav)
        .file_name("audio.wav")
        .mime_str("audio/wav")
        .map_err(|_| "Couldn't prepare the audio upload.")?;
    Ok(Form::new().part("file", file))
}

fn transcript(response: Response) -> Result<Option<String>, &'static str> {
    let Transcript { text } = json_body(response).map_err(|_| INVALID_TRANSCRIPT)?;
    if text.contains('\0') {
        return Err(INVALID_TRANSCRIPT);
    }
    Ok(nonempty(text))
}

fn custom_error(response: Response) -> &'static str {
    let status = response.status();
    let code = json_body::<ErrorEnvelope>(response)
        .ok()
        .and_then(|body| body.error.code);
    match (status.as_u16(), code.as_deref()) {
        (_, Some("audio_transcription_disabled")) => "Enable audio transcription on your endpoint.",
        (_, Some("model_not_allowed")) => {
            "This key can't use the selected transcription model. Check your model and key policy."
        }
        (401, _) | (_, Some("api_key_disabled")) => {
            "The endpoint rejected the API key. Check it in Setup."
        }
        (403, _) => "The endpoint denied access. Check the key and transcription permissions.",
        (404, _) => "The endpoint couldn't find the transcription route or model. Check Setup.",
        (413, _) => "The endpoint rejected the audio size. Try a shorter recording.",
        (500..=599, _) => "The transcription endpoint is unavailable. Try again shortly.",
        _ => {
            "The endpoint returned an unexpected transcription response. Check its URL and model in Setup."
        }
    }
}

fn network_error(error: reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "Transcription timed out. Try another recording."
    } else {
        "Couldn't reach the transcription service. Check your connection and Setup."
    }
}

fn retry_delay(response: &Response) -> Duration {
    let delay = response.headers().get(RETRY_AFTER).and_then(|value| {
        let value = value.to_str().ok()?;
        if let Ok(seconds) = value.parse() {
            return Some(Duration::from_secs(seconds));
        }
        let date = httpdate::parse_http_date(value).ok()?;
        Some(date.duration_since(SystemTime::now()).unwrap_or_default())
    });
    delay
        .unwrap_or(Duration::from_secs(15))
        .clamp(Duration::from_secs(1), Duration::from_secs(3600))
}

fn json_body<T: serde::de::DeserializeOwned>(response: Response) -> Result<T, ()> {
    let mut data = Vec::new();
    response
        .take(MAX_RESPONSE_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|_| ())?;
    if data.len() as u64 > MAX_RESPONSE_BYTES {
        return Err(());
    }
    serde_json::from_slice(&data).map_err(|_| ())
}

fn nonempty(text: String) -> Option<String> {
    (!text.trim().is_empty()).then_some(text)
}

#[derive(Deserialize)]
struct Transcript {
    text: String,
}

#[derive(Deserialize)]
struct ErrorEnvelope {
    error: ErrorDetails,
}

#[derive(Deserialize)]
struct ErrorDetails {
    code: Option<String>,
}

#[derive(Deserialize)]
struct CleanupResult {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Message,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    content: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    fn mock_endpoint(
        status: &'static str,
        extra_headers: &'static str,
        json: &'static str,
    ) -> (Source, std::thread::JoinHandle<(String, String)>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("http://localhost:{port}/test/v1/audio/transcriptions");
        let server = std::thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            let mut request = BufReader::new(socket);
            let mut lines = String::new();
            loop {
                let len = request.read_line(&mut lines).unwrap();
                assert_ne!(len, 0);
                if lines.ends_with("\r\n\r\n") {
                    break;
                }
            }
            let bytes = lines
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse().unwrap())
                })
                .unwrap();
            let mut body = vec![0; bytes];
            request.read_exact(&mut body).unwrap();
            write!(request.get_mut(), "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{extra_headers}\r\n{json}", json.len()).unwrap();
            (lines, String::from_utf8(body).unwrap())
        });
        (
            Source::Custom {
                endpoint: CustomEndpoint::new(&url, "test-whisper", "").unwrap(),
                key: Some(Zeroizing::new("test-key".into())),
            },
            server,
        )
    }

    #[test]
    fn sends_only_the_wav_and_model_and_retains_unicode_text() {
        let (source, server) = mock_endpoint("200 OK", "", r#"{"text":"বাংলা and English"}"#);
        let mut client = TranscriptionClient::new().unwrap();
        assert_eq!(
            client
                .transcribe(&source, b"RIFF-wave-data".to_vec(), &[])
                .unwrap()
                .as_deref(),
            Some("বাংলা and English")
        );
        let (headers, body) = server.join().unwrap();
        assert!(headers.starts_with("POST /test/v1/audio/transcriptions HTTP/1.1\r\n"));
        assert!(
            headers
                .to_ascii_lowercase()
                .contains("authorization: bearer test-key")
        );
        assert!(
            headers
                .to_ascii_lowercase()
                .contains("content-type: multipart/form-data; boundary=")
        );
        assert_eq!(body.matches("Content-Disposition: form-data;").count(), 2);
        assert!(body.contains("name=\"file\"; filename=\"audio.wav\""));
        assert!(body.contains("Content-Type: audio/wav\r\n\r\nRIFF-wave-data"));
        assert!(body.contains("name=\"model\"\r\n\r\ntest-whisper"));
    }

    #[test]
    fn custom_dictionary_uses_a_prompt_and_an_endpoint_can_be_keyless() {
        let (mut source, server) = mock_endpoint("200 OK", "", r#"{"text":""}"#);
        if let Source::Custom { key, .. } = &mut source {
            *key = None;
        }
        let mut client = TranscriptionClient::new().unwrap();
        assert_eq!(
            client.transcribe(
                &source,
                vec![0],
                &["বাংলা".into(), "Flow".into()]
            ),
            Ok(None)
        );
        let (headers, body) = server.join().unwrap();
        assert!(!headers.to_ascii_lowercase().contains("authorization:"));
        assert!(body.contains("name=\"prompt\"\r\n\r\nবাংলা, Flow"));
    }

    #[test]
    fn chatgpt_request_uses_the_chatgpt_destination_and_workspace() {
        let client = TranscriptionClient::new().unwrap();
        let credentials = Credentials {
            token: Zeroizing::new("test-token".into()),
            workspace_id: "test-workspace".into(),
        };
        let request = client
            .chatgpt_request(&credentials, vec![0], &["Flow".into()])
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(request.url().as_str(), chatgpt::TRANSCRIPTION_URL);
        assert_eq!(request.headers()["chatgpt-account-id"], "test-workspace");
        assert_eq!(request.headers()["authorization"], "Bearer test-token");
        assert!(request.headers()["authorization"].is_sensitive());
    }

    fn chat_backend(source: Source) -> PostProcess {
        let Source::Custom { endpoint, key } = source else {
            unreachable!()
        };
        PostProcess {
            backend: TextBackend::Endpoint {
                url: Url::parse(&endpoint.url).unwrap(),
                model: "test-chat".into(),
                key,
            },
            instructions: "Clean this: ${output}".into(),
        }
    }

    #[test]
    fn cleanup_sends_the_transcript_as_its_own_message_and_keeps_a_good_answer() {
        let (source, server) = mock_endpoint(
            "200 OK",
            "",
            r#"{"choices":[{"message":{"content":"Let's meet at 3."},"finish_reason":"stop"}]}"#,
        );
        let client = TranscriptionClient::new().unwrap();
        let cleanup = chat_backend(source);
        assert_eq!(
            client.clean_up(&cleanup, "um let's meet at 2 actually 3").as_deref(),
            Some("Let's meet at 3.")
        );
        let (_, body) = server.join().unwrap();
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["model"], "test-chat");
        assert_eq!(body["messages"][1]["content"], "um let's meet at 2 actually 3");
        let system = body["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("Clean this: [transcript in the user message]"));
    }

    #[test]
    fn cleanup_keeps_the_original_when_the_answer_runs_far_longer() {
        let (source, server) = mock_endpoint(
            "200 OK",
            "",
            r#"{"choices":[{"message":{"content":"Sure! The weather in Paris tomorrow will be sunny with a high of 24 degrees and a light breeze from the west, so bring sunglasses."},"finish_reason":"stop"}]}"#,
        );
        let client = TranscriptionClient::new().unwrap();
        assert_eq!(client.clean_up(&chat_backend(source), "what's the weather"), None);
        server.join().unwrap();
    }

    #[test]
    fn rate_limit_applies_only_to_the_endpoint_that_requested_it() {
        let (source, server) = mock_endpoint("429 Too Many Requests", "Retry-After: 45\r\n", "{}");
        let mut client = TranscriptionClient::new().unwrap();
        assert_eq!(
            client.transcribe(&source, vec![0], &[]),
            Err(RATE_LIMITED)
        );
        server.join().unwrap();
        assert!(
            client.retry_at[source.destination()].saturating_duration_since(Instant::now())
                > Duration::from_secs(40)
        );
        assert_eq!(
            client.transcribe(&source, vec![0], &[]),
            Err(RATE_LIMITED)
        );
        assert_eq!(client.ready(chatgpt::TRANSCRIPTION_URL), Ok(()));
    }
}
