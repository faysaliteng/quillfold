//! The formats that the providers speak: how a question is written, and how the pieces of an answer are read.
//! Each follows the provider's own documentation (December 2026).
use super::client::{Fault, Kind};
use serde_json::{json, Value};

/// A provider that people can choose.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Provider {
    Anthropic,
    OpenAi,
    Gemini,
    OpenRouter,
    /// Any address that speaks the chat format of OpenAI.
    Other,
    Ollama,
    LmStudio,
}
use Provider::*;

/// A question as it goes out: the address behind that of the provider, and what is sent there.
pub struct Request {
    pub path: String,
    pub body: Value,
}
#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct Turn {
    /// Whether the assistant said it.
    pub theirs: bool,
    pub text: String,
    /// A picture that goes along, as a PNG file in Base64. Only this side puts one in.
    #[serde(skip)]
    pub picture: Option<String>,
}
/// What a question may cost at most, in tokens.
#[derive(Clone, Copy, Default)]
pub struct Limits {
    /// What the model can write at once, if known.
    pub output: Option<u64>,
    /// What a model on this computer holds at once.
    pub context: u64,
}

/// A piece of an answer.
#[derive(Debug, PartialEq)]
pub enum Bit {
    Text(String),
    /// The model thinks. What it thinks is not shown.
    Thinking,
    /// The answer is over, and why.
    Why(Why),
    /// The provider will send nothing more.
    End,
    In(u64),
    Out(u64),
    Fault(Value),
}
#[derive(Debug, PartialEq, Clone)]
pub enum Why {
    Done,
    /// The longest answer that the model gives is reached.
    Full,
    /// The model or its provider did not want to answer.
    Refused,
    Other(String),
}

impl Provider {
    pub fn named(name: &str) -> Option<Provider> {
        Some(match name {
            "anthropic" => Anthropic,
            "openai" => OpenAi,
            "gemini" => Gemini,
            "openrouter" => OpenRouter,
            "other" => Other,
            "ollama" => Ollama,
            "lmstudio" => LmStudio,
            _ => return None,
        })
    }
    /// The address, for those that have only one.
    pub fn address(self) -> Option<&'static str> {
        Some(match self {
            Anthropic => "https://api.anthropic.com",
            OpenAi => "https://api.openai.com/v1",
            Gemini => "https://generativelanguage.googleapis.com/v1beta",
            OpenRouter => "https://openrouter.ai/api/v1",
            Other | Ollama | LmStudio => return None,
        })
    }
    pub fn needs_key(self) -> bool {
        matches!(self, Anthropic | OpenAi | Gemini | OpenRouter)
    }
    /// The header that carries the key.
    pub fn key_header(self, key: &str) -> (&'static str, String) {
        match self {
            Gemini => ("x-goog-api-key", key.to_owned()),
            _ => ("authorization", format!("Bearer {key}")),
        }
    }
    pub fn headers(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Anthropic => &[("anthropic-version", "2026-10-21")],
            _ => &[],
        }
    }
    /// Whether an answer comes as server-sent events. The other way is one line of JSON for each piece.
    pub fn events(self) -> bool {
        self != Ollama
    }

    pub fn ask(self, model: &str, system: &str, turns: &[Turn], limits: Limits) -> Request {
        let content = |t: &Turn| match (&t.picture, self) {
            (None, _) | (_, Ollama | Gemini) => json!(t.text),
            (Some(p), Anthropic) => json!([{ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": p } }, { "type": "text", "text": t.text }]),
            (Some(p), _) => json!([{ "type": "text", "text": t.text }, { "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{p}") } }]),
        };
        let role = |t: &Turn| {
            let mut m = json!({ "role": if t.theirs { "assistant" } else { "user" }, "content": content(t) });
            if let (Some(p), Ollama) = (&t.picture, self) {
                m["images"] = json!([p]);
            }
            m
        };
        let roles = || turns.iter().map(role).collect::<Vec<_>>();
        match self {
            Anthropic => {
                // The longest answer has to be given. The model stops by itself long before.
                let most = limits.output.unwrap_or(32_000).min(64_000);
                Request { path: "/v1/messages".into(), body: json!({ "model": model, "max_tokens": most, "system": system, "messages": roles(), "stream": true }) }
            }
            Gemini => {
                let parts = |t: &Turn| t.picture.iter().map(|p| json!({ "inlineData": { "mimeType": "image/png", "data": p } })).chain([json!({ "text": t.text })]).collect::<Vec<_>>();
                let contents: Vec<_> = turns.iter().map(|t| json!({ "role": if t.theirs { "model" } else { "user" }, "parts": parts(t) })).collect();
                let model = if model.contains('/') { model.to_owned() } else { format!("models/{model}") };
                let path = format!("/{}:streamGenerateContent?alt=sse", model.split('/').map(escape).collect::<Vec<_>>().join("/"));
                Request { path, body: json!({ "systemInstruction": { "parts": [{ "text": system }] }, "contents": contents }) }
            }
            Ollama => {
                let mut messages = vec![json!({ "role": "system", "content": system })];
                messages.extend(roles());
                Request { path: "/api/chat".into(), body: json!({ "model": model, "messages": messages, "stream": true, "options": { "num_ctx": limits.context } }) }
            }
            OpenAi | OpenRouter | Other | LmStudio => {
                let mut messages = vec![json!({ "role": "system", "content": system })];
                messages.extend(roles());
                Request { path: "/chat/completions".into(), body: json!({ "model": model, "messages": messages, "stream": true, "stream_options": { "include_usage": true } }) }
            }
        }
    }

    /// Reads one piece of an answer.
    pub fn read(self, data: &[u8]) -> Result<Vec<Bit>, Fault> {
        if data.trim_ascii() == b"[DONE]" {
            return Ok(vec![Bit::End]);
        }
        let v: Value = serde_json::from_slice(data).map_err(|_| Fault::new(Kind::Broken, "The answer could not be read. It is not in the format that this provider uses."))?;
        if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
            return Ok(vec![Bit::Fault(e.clone())]);
        }
        let mut out = vec![];
        let mut text = |t: &Value| {
            if let Some(t) = t.as_str().filter(|t| !t.is_empty()) {
                out.push(Bit::Text(t.to_owned()));
            }
        };
        match self {
            Anthropic => {
                let kind = v["type"].as_str().unwrap_or_default();
                let used = if kind == "message_start" { &v["message"]["usage"] } else { &v["usage"] };
                match kind {
                    "content_block_start" => text(&v["content_block"]["text"]),
                    "content_block_delta" => match v["delta"]["type"].as_str() {
                        Some("text_delta") => text(&v["delta"]["text"]),
                        Some("thinking_delta" | "signature_delta") => out.push(Bit::Thinking),
                        _ => {}
                    },
                    "message_delta" => out.extend(v["delta"]["stop_reason"].as_str().map(|w| {
                        Bit::Why(match w {
                            "end_turn" | "stop_sequence" => Why::Done,
                            "max_tokens" | "model_context_window_exceeded" => Why::Full,
                            "refusal" => Why::Refused,
                            w => Why::Other(w.into()),
                        })
                    })),
                    "message_stop" => out.push(Bit::End),
                    _ => {}
                }
                if kind == "message_start" {
                    let parts = ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"].map(|k| used[k].as_u64());
                    if parts.iter().any(Option::is_some) {
                        out.push(Bit::In(parts.iter().flatten().sum()));
                    }
                }
                out.extend(used["output_tokens"].as_u64().map(Bit::Out));
            }
            Gemini => {
                let c = &v["candidates"][0];
                for p in c["content"]["parts"].as_array().into_iter().flatten() {
                    if p["thought"] == true {
                        out.push(Bit::Thinking);
                    } else if let Some(t) = p["text"].as_str().filter(|t| !t.is_empty()) {
                        out.push(Bit::Text(t.to_owned()));
                    }
                }
                if let Some(w) = c["finishReason"].as_str().filter(|w| *w != "FINISH_REASON_UNSPECIFIED") {
                    out.push(Bit::Why(match w {
                        "STOP" => Why::Done,
                        "MAX_TOKENS" => Why::Full,
                        "SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII" => Why::Refused,
                        w => Why::Other(w.into()),
                    }));
                }
                if v["promptFeedback"]["blockReason"].is_string() {
                    out.push(Bit::Why(Why::Refused));
                }
                let used = &v["usageMetadata"];
                out.extend(used["promptTokenCount"].as_u64().map(Bit::In));
                if let Some(n) = used["candidatesTokenCount"].as_u64() {
                    out.push(Bit::Out(n + used["thoughtsTokenCount"].as_u64().unwrap_or(0)));
                }
            }
            Ollama => {
                text(&v["message"]["content"]);
                if v["message"]["thinking"].as_str().is_some_and(|t| !t.is_empty()) {
                    out.push(Bit::Thinking);
                }
                out.extend(v["prompt_eval_count"].as_u64().map(Bit::In));
                out.extend(v["eval_count"].as_u64().map(Bit::Out));
                if v["done"] == true {
                    out.push(Bit::Why(match v["done_reason"].as_str() {
                        Some("length") => Why::Full,
                        None | Some("stop") => Why::Done,
                        Some(w) => Why::Other(w.into()),
                    }));
                    out.push(Bit::End);
                }
            }
            OpenAi | OpenRouter | Other | LmStudio => {
                let c = &v["choices"][0];
                // Servers that cannot send an answer in pieces send a whole message.
                let part = if c["delta"].is_object() { &c["delta"] } else { &c["message"] };
                text(&part["content"]);
                text(&part["refusal"]);
                if part["refusal"].as_str().is_some_and(|t| !t.is_empty()) {
                    out.push(Bit::Why(Why::Refused));
                }
                if ["reasoning", "reasoning_content"].iter().any(|k| part[*k].as_str().is_some_and(|t| !t.is_empty())) {
                    out.push(Bit::Thinking);
                }
                out.extend(c["finish_reason"].as_str().map(|w| {
                    Bit::Why(match w {
                        "stop" => Why::Done,
                        "length" => Why::Full,
                        "content_filter" => Why::Refused,
                        w => Why::Other(w.into()),
                    })
                }));
                out.extend(v["usage"]["prompt_tokens"].as_u64().map(Bit::In));
                out.extend(v["usage"]["completion_tokens"].as_u64().map(Bit::Out));
            }
        }
        Ok(out)
    }

    /// Where the list of models is. It may come in pages: `after` is what the last one gave.
    pub fn models_path(self, after: Option<&str>) -> String {
        let after = after.map(escape);
        match (self, after) {
            (Anthropic, None) => "/v1/models?limit=1000".into(),
            (Anthropic, Some(a)) => format!("/v1/models?limit=1000&after_id={a}"),
            (Gemini, None) => "/models?pageSize=1000".into(),
            (Gemini, Some(a)) => format!("/models?pageSize=1000&pageToken={a}"),
            (Ollama, _) => "/api/tags".into(),
            _ => "/models".into(),
        }
    }
    /// The models of a list, and what to ask for the next page.
    pub fn read_models(self, v: &Value) -> Option<(Vec<Model>, Option<String>)> {
        let s = |v: &Value| v.as_str().map(str::to_owned);
        let list = v[if matches!(self, Gemini | Ollama) { "models" } else { "data" }].as_array()?;
        let models = list.iter().filter_map(|m| {
            Some(match self {
                Anthropic => Model { name: s(&m["display_name"]), input: m["max_input_tokens"].as_u64(), output: m["max_tokens"].as_u64(), ..Model::of(s(&m["id"])?) },
                Gemini => {
                    if m["supportedGenerationMethods"].as_array().is_some_and(|a| !a.iter().any(|x| x == "generateContent")) {
                        return None;
                    }
                    let id = s(&m["name"])?;
                    Model { name: s(&m["displayName"]), input: m["inputTokenLimit"].as_u64(), output: m["outputTokenLimit"].as_u64(), ..Model::of(id.strip_prefix("models/").unwrap_or(&id).into()) }
                }
                OpenRouter => Model { name: s(&m["name"]), input: m["context_length"].as_u64(), output: m["top_provider"]["max_completion_tokens"].as_u64(), ..Model::of(s(&m["id"])?) },
                Ollama => Model { away: s(&m["remote_host"]).filter(|h| !h.is_empty()), ..Model::of(s(&m["model"]).or(s(&m["name"]))?) },
                OpenAi | Other | LmStudio => Model::of(s(&m["id"])?),
            })
        });
        let next = match self {
            Anthropic if v["has_more"] == true => s(&v["last_id"]),
            Gemini => s(&v["nextPageToken"]).filter(|t| !t.is_empty()),
            _ => None,
        };
        Some((models.collect(), next))
    }
}

#[derive(serde::Serialize, Debug, Default, PartialEq)]
pub struct Model {
    pub id: String,
    pub name: Option<String>,
    pub input: Option<u64>,
    pub output: Option<u64>,
    /// Where a model runs that Ollama lists but that is not on this computer.
    pub away: Option<String>,
}
impl Model {
    fn of(id: String) -> Model {
        Model { id, ..Model::default() }
    }
}

fn escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Cuts what comes in into the pieces of an answer. It may arrive cut at any byte.
pub struct Pieces {
    events: bool,
    line: Vec<u8>,
    data: Vec<u8>,
}
/// No piece of an answer is this long.
const LONGEST: usize = 8 << 20;

impl Pieces {
    pub fn new(events: bool) -> Pieces {
        Pieces { events, line: vec![], data: vec![] }
    }
    pub fn push(&mut self, mut bytes: &[u8], out: &mut Vec<Vec<u8>>) -> Result<(), Fault> {
        while let Some(end) = bytes.iter().position(|b| *b == b'\n') {
            self.line.extend_from_slice(&bytes[..end]);
            bytes = &bytes[end + 1..];
            self.end_line(out);
        }
        self.line.extend_from_slice(bytes);
        if self.line.len() + self.data.len() > LONGEST {
            return Err(Fault::new(Kind::Broken, "The answer could not be read. A piece of it is far too long."));
        }
        Ok(())
    }
    /// The last piece may come without the end of its line.
    pub fn finish(&mut self, out: &mut Vec<Vec<u8>>) {
        self.end_line(out);
        self.end_event(out);
    }
    fn end_line(&mut self, out: &mut Vec<Vec<u8>>) {
        let line = std::mem::take(&mut self.line);
        let line = line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if !self.events {
            if !line.trim_ascii().is_empty() {
                out.push(line.to_vec());
            }
        } else if line.is_empty() {
            self.end_event(out);
        } else if let Some(d) = line.strip_prefix(b"data:") {
            if !self.data.is_empty() {
                self.data.push(b'\n');
            }
            self.data.extend_from_slice(d.strip_prefix(b" ").unwrap_or(d));
        }
        // Comments, names of events and their numbers say nothing that the data does not.
    }
    fn end_event(&mut self, out: &mut Vec<Vec<u8>>) {
        if !self.data.trim_ascii().is_empty() {
            out.push(std::mem::take(&mut self.data));
        }
        self.data.clear();
    }
}
