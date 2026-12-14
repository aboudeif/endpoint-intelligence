//! AI orchestrator (SOURCE_OF_TRUTH §11).
//!
//! Safety by construction (§11.6, §11.8, §18):
//! * The tool registry contains **only** the read-only tools listed in
//!   §11.8. There is no shell, SQL, firewall, process-control or policy
//!   tool to call — enforcement is by absence, verified by a test.
//! * Cloud providers are gated by an explicit consent flag and every
//!   message passes the privacy redactor before it leaves the machine.
//! * Answers are expected to cite evidence ids; [`EvidenceValidator`]
//!   flags citations that do not exist in the supplied context and
//!   sentences that make claims without any citation.
//! * Local providers use an OpenAI-compatible HTTP API (Ollama, llama.cpp,
//!   …) so the product is not tied to one model (§11.2).

use ei_common::EventEnvelope;
use ei_configuration::AppConfig;
use ei_storage_sqlite::{EventFilter, EventStore, MAX_QUERY_LIMIT};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, thiserror::Error)]
pub enum AiError {
    #[error("cloud AI requires explicit user consent; consent flag is off")]
    ConsentRequired,
    #[error("cloud AI endpoint is not configured")]
    CloudNotConfigured,
    #[error("provider request failed: {0}")]
    Provider(String),
    #[error("storage error: {0}")]
    Storage(#[from] ei_storage_sqlite::StorageError),
    #[error("unknown tool: {0}")]
    UnknownTool(String),
    #[error("invalid tool arguments: {0}")]
    InvalidArguments(String),
}

pub type Result<T> = std::result::Result<T, AiError>;

/// Tunables (§6: named, justified).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiConfig {
    /// HTTP timeout for a model call. Local models on CPU can be slow;
    /// 120 s avoids cutting off legitimate generations while still
    /// bounding a hung endpoint.
    pub request_timeout_secs: u64,
    /// Sampling temperature: low, because answers must stay grounded in
    /// evidence rather than creative.
    pub temperature: f64,
    /// Cap on evidence items placed in one context/prompt, so a busy
    /// process cannot produce an unbounded prompt.
    pub max_context_evidence: usize,
    /// Cap on events scanned by read-only tools per call.
    pub max_tool_events: usize,
    /// Default local model name when the caller does not pick one. This is
    /// a *default*, overridable in configuration/UI; Ollama's common
    /// small model keeps first-run setup light.
    pub default_local_model: String,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            request_timeout_secs: 120,
            temperature: 0.2,
            max_context_evidence: 200,
            max_tool_events: MAX_QUERY_LIMIT,
            default_local_model: "llama3.1".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".into(),
            content: content.into(),
        }
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: content.into(),
        }
    }
}

/// A chat provider. Implementations: [`LocalAdapter`], [`CloudAdapter`],
/// and test doubles in downstream crates.
pub trait Provider {
    fn name(&self) -> &str;
    fn chat(&self, messages: &[ChatMessage]) -> Result<String>;
}

/// OpenAI-compatible endpoint joining: accepts a base like
/// `http://127.0.0.1:11434`, `.../v1`, or a full `.../chat/completions`.
pub fn chat_completions_url(endpoint: &str) -> String {
    let trimmed = endpoint.trim_end_matches('/');
    if trimmed.ends_with("/chat/completions") {
        trimmed.to_string()
    } else if trimmed.ends_with("/v1") {
        format!("{trimmed}/chat/completions")
    } else {
        format!("{trimmed}/v1/chat/completions")
    }
}

/// Shared OpenAI-compatible HTTP transport used by both adapters.
struct OpenAiCompatibleTransport {
    endpoint: String,
    model: String,
    api_key: Option<String>,
    config: AiConfig,
}

impl OpenAiCompatibleTransport {
    fn chat(&self, messages: &[ChatMessage]) -> Result<String> {
        let url = chat_completions_url(&self.endpoint);
        let body = json!({
            "model": self.model,
            "messages": messages,
            "temperature": self.config.temperature,
            "stream": false,
        });
        let api_key = self.api_key.clone();
        let timeout = std::time::Duration::from_secs(self.config.request_timeout_secs);
        // Run the async request on a dedicated thread with its own runtime:
        // callers may already be inside a tokio runtime, where block_on
        // would panic.
        let handle = std::thread::spawn(move || -> std::result::Result<String, String> {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            runtime.block_on(async move {
                let client = reqwest::Client::builder()
                    .timeout(timeout)
                    .build()
                    .map_err(|e| e.to_string())?;
                let mut request = client.post(&url).json(&body);
                if let Some(key) = &api_key {
                    request = request.bearer_auth(key);
                }
                let response = request.send().await.map_err(|e| e.to_string())?;
                let status = response.status();
                let text = response.text().await.map_err(|e| e.to_string())?;
                if !status.is_success() {
                    return Err(format!("HTTP {status}: {text}"));
                }
                let parsed: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                parsed
                    .get("choices")
                    .and_then(|c| c.get(0))
                    .and_then(|c| c.get("message"))
                    .and_then(|m| m.get("content"))
                    .and_then(|c| c.as_str())
                    .map(|s| s.to_string())
                    .ok_or_else(|| format!("unexpected provider response shape: {text}"))
            })
        });
        match handle.join() {
            Ok(Ok(content)) => Ok(content),
            Ok(Err(e)) => Err(AiError::Provider(e)),
            Err(_) => Err(AiError::Provider("provider thread panicked".into())),
        }
    }
}

/// Local model adapter (Ollama / llama.cpp / any OpenAI-compatible local
/// API). Telemetry stays on the machine.
pub struct LocalAdapter {
    transport: OpenAiCompatibleTransport,
    display_name: String,
}

impl LocalAdapter {
    pub fn new(endpoint: impl Into<String>, model: impl Into<String>, config: AiConfig) -> Self {
        let endpoint = endpoint.into();
        Self {
            display_name: format!("local:{endpoint}"),
            transport: OpenAiCompatibleTransport {
                endpoint,
                model: model.into(),
                api_key: None,
                config,
            },
        }
    }

    /// Build from application configuration (`ai_local_endpoint`).
    pub fn from_app_config(app: &AppConfig, model: Option<String>, config: AiConfig) -> Self {
        let model = model.unwrap_or_else(|| config.default_local_model.clone());
        Self::new(app.ai_local_endpoint.clone(), model, config)
    }
}

impl Provider for LocalAdapter {
    fn name(&self) -> &str {
        &self.display_name
    }
    fn chat(&self, messages: &[ChatMessage]) -> Result<String> {
        self.transport.chat(messages)
    }
}

// ---------------------------------------------------------------------------
// Privacy filter / redaction (§11.3, §11.4)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedactionConfig {
    pub redact_paths: bool,
    pub redact_usernames: bool,
    pub redact_ips: bool,
    pub redact_emails: bool,
    /// Extra literal strings to remove (e.g. the current user's name).
    pub extra_literals: Vec<String>,
}

impl Default for RedactionConfig {
    fn default() -> Self {
        Self {
            redact_paths: true,
            redact_usernames: true,
            redact_ips: true,
            redact_emails: true,
            extra_literals: Vec::new(),
        }
    }
}

/// Pure redactor. Deliberately conservative pattern scanning (no regex
/// dependency): Windows paths, Unix home paths, IPv4 addresses, e-mail
/// addresses and configured literals are replaced with placeholders that
/// keep the sentence readable for the model.
pub fn redact(text: &str, config: &RedactionConfig) -> String {
    let mut out = text.to_string();
    for literal in &config.extra_literals {
        if !literal.is_empty() {
            out = out.replace(literal.as_str(), "[redacted]");
        }
    }
    if config.redact_emails {
        out = redact_emails(&out);
    }
    if config.redact_paths {
        out = redact_windows_paths(&out);
        out = redact_unix_home_paths(&out);
    }
    if config.redact_usernames {
        // `Users\<name>` / `home/<name>` remnants if paths were kept.
        out = redact_after_marker(&out, "Users\\", "[user]");
        out = redact_after_marker(&out, "home/", "[user]");
    }
    if config.redact_ips {
        out = redact_ipv4(&out);
    }
    out
}

fn is_path_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '\\' | '/' | '.' | '_' | '-' | ' ' | '(' | ')')
}

fn redact_windows_paths(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let is_drive = i + 2 < chars.len()
            && chars[i].is_ascii_alphabetic()
            && chars[i + 1] == ':'
            && chars[i + 2] == '\\';
        if is_drive {
            let mut j = i + 3;
            while j < chars.len() && is_path_char(chars[j]) {
                j += 1;
            }
            // Keep the final file name: it is usually the analytically
            // useful part; the directory chain carries the username.
            let path: String = chars[i..j].iter().collect();
            let file_name = path.rsplit('\\').next().unwrap_or("");
            out.push_str("[path]\\");
            out.push_str(file_name.trim_end());
            i = j;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn redact_unix_home_paths(text: &str) -> String {
    let mut out = text.to_string();
    for marker in ["/home/", "/Users/"] {
        while let Some(start) = out.find(marker) {
            let rest = &out[start + marker.len()..];
            let end = rest
                .find(|c: char| !(c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-')))
                .unwrap_or(rest.len());
            let path = &rest[..end];
            let file_name = path.rsplit('/').next().unwrap_or("");
            let replacement = format!("[path]/{file_name}");
            out.replace_range(start..start + marker.len() + end, &replacement);
        }
    }
    out
}

fn redact_after_marker(text: &str, marker: &str, replacement: &str) -> String {
    let mut out = text.to_string();
    let mut search_from = 0;
    while let Some(pos) = out[search_from..].find(marker) {
        let start = search_from + pos + marker.len();
        let rest = &out[start..];
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | '_' | '-')))
            .unwrap_or(rest.len());
        if end == 0 {
            search_from = start;
            continue;
        }
        out.replace_range(start..start + end, replacement);
        search_from = start + replacement.len();
    }
    out
}

fn redact_ipv4(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let mut j = i;
            while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '.') {
                j += 1;
            }
            let token: String = chars[i..j].iter().collect();
            let parts: Vec<&str> = token.trim_end_matches('.').split('.').collect();
            let is_ipv4 = parts.len() == 4
                && parts.iter().all(|p| {
                    !p.is_empty()
                        && p.len() <= 3
                        && p.parse::<u16>().map(|v| v <= 255).unwrap_or(false)
                });
            if is_ipv4 {
                out.push_str("[ip]");
                // Preserve a trailing dot that was sentence punctuation.
                if token.ends_with('.') {
                    out.push('.');
                }
            } else {
                out.push_str(&token);
            }
            i = j;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn redact_emails(text: &str) -> String {
    text.split_whitespace()
        .map(|word| {
            let core = word.trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')' | '"'));
            if core.contains('@')
                && core
                    .rsplit('@')
                    .next()
                    .map(|domain| domain.contains('.'))
                    .unwrap_or(false)
            {
                word.replace(core, "[email]")
            } else {
                word.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Cloud adapter: same interface, but consent-gated and redacting (§11.3).
/// Without consent it refuses *before* any network activity.
pub struct CloudAdapter {
    transport: OpenAiCompatibleTransport,
    consent_granted: bool,
    redaction: RedactionConfig,
    display_name: String,
}

impl CloudAdapter {
    pub fn new(
        endpoint: impl Into<String>,
        model: impl Into<String>,
        api_key: Option<String>,
        consent_granted: bool,
        redaction: RedactionConfig,
        config: AiConfig,
    ) -> Self {
        let endpoint = endpoint.into();
        Self {
            display_name: format!("cloud:{endpoint}"),
            transport: OpenAiCompatibleTransport {
                endpoint,
                model: model.into(),
                api_key,
                config,
            },
            consent_granted,
            redaction,
        }
    }

    /// Build from application configuration. `ai_cloud_enabled` is the
    /// consent flag; an empty endpoint is a configuration error surfaced
    /// at call time (so the UI can explain it), not a panic.
    pub fn from_app_config(
        app: &AppConfig,
        model: impl Into<String>,
        api_key: Option<String>,
        config: AiConfig,
    ) -> Self {
        Self::new(
            app.ai_cloud_endpoint.clone(),
            model,
            api_key,
            app.ai_cloud_enabled,
            RedactionConfig::default(),
            config,
        )
    }

    pub fn consent_granted(&self) -> bool {
        self.consent_granted
    }
}

impl Provider for CloudAdapter {
    fn name(&self) -> &str {
        &self.display_name
    }
    fn chat(&self, messages: &[ChatMessage]) -> Result<String> {
        if !self.consent_granted {
            return Err(AiError::ConsentRequired);
        }
        if self.transport.endpoint.trim().is_empty() {
            return Err(AiError::CloudNotConfigured);
        }
        let redacted: Vec<ChatMessage> = messages
            .iter()
            .map(|m| ChatMessage {
                role: m.role.clone(),
                content: redact(&m.content, &self.redaction),
            })
            .collect();
        self.transport.chat(&redacted)
    }
}

// ---------------------------------------------------------------------------
// Context builder (§11.1, §11.7)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Selection {
    pub process_instance_id: Option<String>,
    pub entity_id: Option<String>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceItem {
    /// Stable id the model must cite: the event id, or a record id.
    pub evidence_id: String,
    pub kind: String,
    pub occurred_at_ms: Option<i64>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiContext {
    pub selection: Selection,
    pub process: Option<Value>,
    pub connections: Vec<Value>,
    pub file_activity: Vec<Value>,
    pub dns_observations: Vec<Value>,
    pub timeline: Vec<EvidenceItem>,
    pub limitations: Vec<String>,
}

impl AiContext {
    pub fn evidence_ids(&self) -> Vec<String> {
        self.timeline
            .iter()
            .map(|e| e.evidence_id.clone())
            .collect()
    }
}

pub struct ContextBuilder<'a> {
    store: &'a EventStore,
    config: AiConfig,
}

impl<'a> ContextBuilder<'a> {
    pub fn new(store: &'a EventStore, config: AiConfig) -> Self {
        Self { store, config }
    }

    pub fn build(&self, selection: Selection) -> Result<AiContext> {
        let mut limitations = Vec::new();
        let process = match &selection.process_instance_id {
            Some(id) => match self.store.get_process_instance(id)? {
                Some(p) => Some(serde_json::to_value(p).unwrap_or(Value::Null)),
                None => {
                    limitations.push(format!(
                        "process instance {id} not found in retained telemetry"
                    ));
                    None
                }
            },
            None => None,
        };
        let connections: Vec<Value> = self
            .store
            .list_connections(selection.process_instance_id.as_deref())?
            .into_iter()
            .map(|c| serde_json::to_value(c).unwrap_or(Value::Null))
            .collect();

        let filter = EventFilter {
            since_ms: selection.start_ms,
            until_ms: selection.end_ms,
            entity_id: selection.entity_id.clone(),
            process_instance_id: selection.process_instance_id.clone(),
            limit: Some(self.config.max_context_evidence.min(MAX_QUERY_LIMIT)),
            ..Default::default()
        };
        let mut events = self.store.query_events(&filter)?;
        events.sort_by_key(|e| e.occurred_at);
        if events.len() >= self.config.max_context_evidence {
            limitations.push(format!(
                "timeline truncated at {} evidence items; narrow the selection for completeness",
                self.config.max_context_evidence
            ));
        }
        let timeline: Vec<EvidenceItem> = events.iter().map(evidence_item).collect();

        let file_activity = records_for_selection(
            self.store,
            "file_activities",
            &selection,
            self.config.max_context_evidence,
        )?;
        // Record kind in the store allowlist is "dns".
        let dns_observations = records_for_selection(
            self.store,
            "dns",
            &selection,
            self.config.max_context_evidence,
        )?;
        if file_activity.is_empty() {
            limitations.push(
                "no stored file-activity records matched the selection; file events in the \
                 timeline (if any) are the available evidence"
                    .to_string(),
            );
        }
        Ok(AiContext {
            selection,
            process,
            connections,
            file_activity,
            dns_observations,
            timeline,
            limitations,
        })
    }
}

fn evidence_item(event: &EventEnvelope) -> EvidenceItem {
    EvidenceItem {
        evidence_id: event.event_id.clone(),
        kind: event.event_type.clone(),
        occurred_at_ms: Some(event.occurred_at),
        summary: format!(
            "{} on {} (provider {}, attribution {:?}, confidence {:.2}) payload={}",
            event.event_type,
            event.entity_id,
            event.provider,
            event.attribution,
            event.confidence,
            event.payload
        ),
    }
}

fn records_for_selection(
    store: &EventStore,
    kind: &str,
    selection: &Selection,
    cap: usize,
) -> Result<Vec<Value>> {
    let records = store.list_records(kind)?;
    let mut out = Vec::new();
    for record in records {
        let matches_process = selection
            .process_instance_id
            .as_ref()
            .map(|id| value_contains(&record, id))
            .unwrap_or(true);
        let matches_entity = selection
            .entity_id
            .as_ref()
            .map(|id| value_contains(&record, id))
            .unwrap_or(true);
        if matches_process && matches_entity {
            out.push(record);
            if out.len() >= cap {
                break;
            }
        }
    }
    Ok(out)
}

fn value_contains(value: &Value, needle: &str) -> bool {
    match value {
        Value::String(s) => s == needle,
        Value::Array(items) => items.iter().any(|v| value_contains(v, needle)),
        Value::Object(map) => map.values().any(|v| value_contains(v, needle)),
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Prompt generator (§11.7) — copy/export ready
// ---------------------------------------------------------------------------

pub struct PromptGenerator;

impl PromptGenerator {
    /// Render a self-contained prompt: context, evidence with ids, time
    /// range, question, expected format, known limitations.
    pub fn generate(context: &AiContext, question: &str) -> String {
        let mut out = String::new();
        out.push_str(
            "You are analyzing endpoint telemetry evidence. Rules:\n\
             - Cite evidence ids in square brackets, e.g. [evidence:<id>], for every claim.\n\
             - Separate observations from inferences. Correlation is not causation.\n\
             - If data is missing, say so; do not invent facts.\n\
             - A deviation from baseline is not, by itself, proof of harmful intent.\n\n",
        );
        out.push_str("## Selection\n\n");
        out.push_str(&format!(
            "- Process instance: {}\n- Entity: {}\n- Time range (epoch ms): {} .. {}\n\n",
            context
                .selection
                .process_instance_id
                .as_deref()
                .unwrap_or("-"),
            context.selection.entity_id.as_deref().unwrap_or("-"),
            context
                .selection
                .start_ms
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".into()),
            context
                .selection
                .end_ms
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".into()),
        ));
        if let Some(process) = &context.process {
            out.push_str(&format!(
                "## Process\n\n```json\n{}\n```\n\n",
                serde_json::to_string_pretty(process).unwrap_or_default()
            ));
        }
        if !context.connections.is_empty() {
            out.push_str(&format!(
                "## Connections\n\n```json\n{}\n```\n\n",
                serde_json::to_string_pretty(&context.connections).unwrap_or_default()
            ));
        }
        if !context.file_activity.is_empty() {
            out.push_str(&format!(
                "## File activity\n\n```json\n{}\n```\n\n",
                serde_json::to_string_pretty(&context.file_activity).unwrap_or_default()
            ));
        }
        if !context.dns_observations.is_empty() {
            out.push_str(&format!(
                "## DNS observations\n\n```json\n{}\n```\n\n",
                serde_json::to_string_pretty(&context.dns_observations).unwrap_or_default()
            ));
        }
        out.push_str("## Evidence timeline\n\n");
        if context.timeline.is_empty() {
            out.push_str("No evidence events matched the selection.\n");
        } else {
            for item in &context.timeline {
                out.push_str(&format!(
                    "- [evidence:{}] {} {}\n",
                    item.evidence_id,
                    item.occurred_at_ms
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "-".into()),
                    item.summary
                ));
            }
        }
        out.push_str("\n## Known limitations\n\n");
        if context.limitations.is_empty() {
            out.push_str("- None recorded for this context.\n");
        } else {
            for limitation in &context.limitations {
                out.push_str(&format!("- {limitation}\n"));
            }
        }
        out.push_str(&format!(
            "\n## Question\n\n{question}\n\n\
             ## Expected answer format\n\n\
             1. Observations (each cited with [evidence:<id>])\n\
             2. Inferences, labelled as such\n\
             3. Missing data / uncertainty\n\
             4. Suggested next investigation steps (read-only)\n"
        ));
        out
    }
}

// ---------------------------------------------------------------------------
// Evidence validator (§11.6)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationReport {
    pub cited_ids: Vec<String>,
    /// Cited ids that do not exist in the context — invented references.
    pub unknown_ids: Vec<String>,
    /// Sentences making statements with no citation at all.
    pub uncited_sentences: Vec<String>,
    pub is_grounded: bool,
}

pub struct EvidenceValidator;

impl EvidenceValidator {
    /// Extract `[evidence:<id>]` citations and check them against the
    /// context. Heuristic, stated as such: headings, questions and very
    /// short fragments are not treated as claims.
    pub fn validate(answer: &str, context: &AiContext) -> ValidationReport {
        let known: Vec<String> = context.evidence_ids();
        let mut cited: Vec<String> = Vec::new();
        let mut rest = answer;
        while let Some(start) = rest.find("[evidence:") {
            let after = &rest[start + "[evidence:".len()..];
            match after.find(']') {
                Some(end) => {
                    let id = after[..end].trim().to_string();
                    if !cited.contains(&id) {
                        cited.push(id);
                    }
                    rest = &after[end + 1..];
                }
                None => break,
            }
        }
        let unknown_ids: Vec<String> = cited
            .iter()
            .filter(|id| !known.contains(id))
            .cloned()
            .collect();

        const MIN_CLAIM_WORDS: usize = 6;
        let mut uncited = Vec::new();
        for sentence in split_sentences(answer) {
            let trimmed = sentence.trim();
            if trimmed.is_empty()
                || trimmed.starts_with('#')
                || trimmed.ends_with('?')
                || trimmed.split_whitespace().count() < MIN_CLAIM_WORDS
            {
                continue;
            }
            if !trimmed.contains("[evidence:") {
                uncited.push(trimmed.to_string());
            }
        }
        let is_grounded = unknown_ids.is_empty() && uncited.is_empty() && !cited.is_empty();
        ValidationReport {
            cited_ids: cited,
            unknown_ids,
            uncited_sentences: uncited,
            is_grounded,
        }
    }
}

fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        current.push(c);
        if matches!(c, '.' | '!' | '?' | '\n') {
            out.push(std::mem::take(&mut current));
        }
    }
    if !current.trim().is_empty() {
        out.push(current);
    }
    out
}

// ---------------------------------------------------------------------------
// Intent router (§11.1)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    ExplainResourceUsage,
    ProcessTree,
    NetworkConnections,
    FileActivity,
    DnsHistory,
    Timeline,
    UnusualActivity,
    GeneralQuestion,
}

impl Intent {
    /// The read-only tool that best serves this intent, if any.
    pub fn suggested_tool(&self) -> Option<&'static str> {
        match self {
            Self::ExplainResourceUsage => Some("get_system_resource_history"),
            Self::ProcessTree => Some("get_process_tree"),
            Self::NetworkConnections => Some("get_process_connections"),
            Self::FileActivity => Some("get_process_file_activity"),
            Self::DnsHistory => Some("get_dns_history"),
            Self::Timeline => Some("get_process_timeline"),
            Self::UnusualActivity => Some("compare_process_behavior"),
            Self::GeneralQuestion => None,
        }
    }
}

/// Simple keyword routing (English + Arabic terms from §11.5 examples).
/// Deterministic and testable; a model-based router can replace it later
/// behind the same enum.
pub fn route_intent(question: &str) -> Intent {
    let q = question.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| q.contains(w));
    if has(&["dns", "domain", "اسم النطاق"]) {
        Intent::DnsHistory
    } else if has(&[
        "child",
        "children",
        "spawn",
        "tree",
        "أنشأها",
        "عمليات فرعية",
    ]) {
        Intent::ProcessTree
    } else if has(&["connection", "network", "socket", "اتصال", "اتصالات", "شبكة"])
    {
        Intent::NetworkConnections
    } else if has(&["file", "ملف", "ملفات"]) {
        Intent::FileActivity
    } else if has(&["memory", "cpu", "resource", "ذاكرة", "معالج", "استهلاك"]) {
        Intent::ExplainResourceUsage
    } else if has(&["unusual", "anomaly", "غير معتاد", "شاذ"]) {
        Intent::UnusualActivity
    } else if has(&["before", "timeline", "when", "قبل", "متى", "ماذا حدث"]) {
        Intent::Timeline
    } else {
        Intent::GeneralQuestion
    }
}

// ---------------------------------------------------------------------------
// Read-only tool registry (§11.8)
// ---------------------------------------------------------------------------

/// The complete §11.8 read-only tool list. Nothing else is callable.
pub const READ_ONLY_TOOLS: &[&str] = &[
    "get_process_details",
    "get_process_tree",
    "get_process_connections",
    "get_process_file_activity",
    "get_dns_history",
    "get_socket_details",
    "get_flow_statistics",
    "search_events",
    "get_process_timeline",
    "investigate_entity",
    "compare_process_behavior",
    "get_system_resource_history",
];

/// Tool names that must never appear in the registry (§11.8, §18).
pub const FORBIDDEN_TOOLS: &[&str] = &[
    "execute_shell",
    "run_powershell",
    "execute_sql",
    "modify_firewall",
    "terminate_process",
    "block_connection",
    "allow_connection",
    "modify_policy",
    "delete_data",
];

pub struct ToolRegistry<'a> {
    store: &'a EventStore,
    config: AiConfig,
}

impl<'a> ToolRegistry<'a> {
    pub fn new(store: &'a EventStore, config: AiConfig) -> Self {
        Self { store, config }
    }

    pub fn tool_names(&self) -> &'static [&'static str] {
        READ_ONLY_TOOLS
    }

    /// JSON-schema-ish description of every tool, for model/tool listing
    /// export (mirrored in `ai/tools/registry.json`).
    pub fn describe_tools(&self) -> Value {
        json!(READ_ONLY_TOOLS
            .iter()
            .map(|name| json!({
                "name": name,
                "read_only": true,
                "description": tool_description(name),
            }))
            .collect::<Vec<_>>())
    }

    /// Execute one read-only tool. Unknown names — including every
    /// control/shell/SQL name — are rejected.
    pub fn call(&self, name: &str, args: &Value) -> Result<Value> {
        if !READ_ONLY_TOOLS.contains(&name) {
            return Err(AiError::UnknownTool(name.to_string()));
        }
        match name {
            "get_process_details" => self.get_process_details(args),
            "get_process_tree" => self.get_process_tree(args),
            "get_process_connections" => self.get_process_connections(args),
            "get_process_file_activity" => self.records_tool("file_activities", args),
            "get_dns_history" => self.records_tool("dns", args),
            "get_socket_details" => self.get_socket_details(args),
            "get_flow_statistics" => self.get_flow_statistics(args),
            "search_events" => self.search_events(args),
            "get_process_timeline" => self.get_process_timeline(args),
            "investigate_entity" => self.investigate_entity(args),
            "compare_process_behavior" => self.compare_process_behavior(args),
            "get_system_resource_history" => self.get_system_resource_history(args),
            _ => Err(AiError::UnknownTool(name.to_string())),
        }
    }

    fn arg_str<'b>(&self, args: &'b Value, key: &str) -> Result<&'b str> {
        args.get(key)
            .and_then(|v| v.as_str())
            .ok_or_else(|| AiError::InvalidArguments(format!("missing string argument {key}")))
    }

    fn events_for_process(&self, process_instance_id: &str) -> Result<Vec<EventEnvelope>> {
        let filter = EventFilter {
            process_instance_id: Some(process_instance_id.to_string()),
            limit: Some(self.config.max_tool_events.min(MAX_QUERY_LIMIT)),
            ..Default::default()
        };
        Ok(self.store.query_events(&filter)?)
    }

    fn get_process_details(&self, args: &Value) -> Result<Value> {
        let id = self.arg_str(args, "process_instance_id")?;
        match self.store.get_process_instance(id)? {
            Some(p) => Ok(json!({"found": true, "process": p})),
            None => Ok(json!({"found": false, "process_instance_id": id})),
        }
    }

    fn get_process_tree(&self, args: &Value) -> Result<Value> {
        let root = self.arg_str(args, "process_instance_id")?;
        let all = self.store.list_process_instances(false)?;
        // Breadth-first descendants, bounded by the stored set itself.
        let mut tree: Vec<Value> = Vec::new();
        let mut frontier = vec![root.to_string()];
        let mut seen: Vec<String> = Vec::new();
        while let Some(current) = frontier.pop() {
            if seen.contains(&current) {
                continue;
            }
            seen.push(current.clone());
            if let Some(proc) = all.iter().find(|p| p.instance_id == current) {
                tree.push(serde_json::to_value(proc).unwrap_or(Value::Null));
            }
            for child in all
                .iter()
                .filter(|p| p.parent_instance_id.as_deref() == Some(current.as_str()))
            {
                frontier.push(child.instance_id.clone());
            }
        }
        Ok(json!({"root": root, "processes": tree}))
    }

    fn get_process_connections(&self, args: &Value) -> Result<Value> {
        let id = self.arg_str(args, "process_instance_id")?;
        let connections = self.store.list_connections(Some(id))?;
        Ok(json!({"process_instance_id": id, "connections": connections}))
    }

    fn records_tool(&self, kind: &str, args: &Value) -> Result<Value> {
        let selection = Selection {
            process_instance_id: args
                .get("process_instance_id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            entity_id: args
                .get("entity_id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            ..Default::default()
        };
        let records = records_for_selection(
            self.store,
            kind,
            &selection,
            self.config.max_context_evidence,
        )?;
        // Fall back to file/DNS events when no dedicated records exist, so
        // the answer can still cite evidence.
        if records.is_empty() {
            if let Some(proc_id) = &selection.process_instance_id {
                let prefix = if kind == "dns" {
                    "network.dns"
                } else {
                    "file."
                };
                let events: Vec<Value> = self
                    .events_for_process(proc_id)?
                    .into_iter()
                    .filter(|e| e.event_type.starts_with(prefix))
                    .map(|e| serde_json::to_value(e).unwrap_or(Value::Null))
                    .collect();
                return Ok(json!({"records": [], "events": events,
                    "note": "no dedicated records; showing matching events"}));
            }
        }
        Ok(json!({"records": records}))
    }

    fn get_socket_details(&self, args: &Value) -> Result<Value> {
        let connection_id = self.arg_str(args, "connection_id")?;
        let found = self
            .store
            .list_connections(None)?
            .into_iter()
            .find(|c| c.id == connection_id);
        match found {
            Some(c) => Ok(json!({"found": true, "connection": c})),
            None => Ok(json!({"found": false, "connection_id": connection_id})),
        }
    }

    fn get_flow_statistics(&self, args: &Value) -> Result<Value> {
        let connections = match args.get("process_instance_id").and_then(|v| v.as_str()) {
            Some(id) => self.store.list_connections(Some(id))?,
            None => self.store.list_connections(None)?,
        };
        let total_sent: u64 = connections.iter().map(|c| c.bytes_sent).sum();
        let total_received: u64 = connections.iter().map(|c| c.bytes_received).sum();
        let mut by_protocol: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for c in &connections {
            *by_protocol.entry(c.protocol.clone()).or_default() += 1;
        }
        Ok(json!({
            "connection_count": connections.len(),
            "total_bytes_sent": total_sent,
            "total_bytes_received": total_received,
            "connections_by_protocol": by_protocol,
            "note": "byte counters are as reported by collectors; missing counters are zero, not estimated"
        }))
    }

    fn search_events(&self, args: &Value) -> Result<Value> {
        let filter = EventFilter {
            since_ms: args.get("since_ms").and_then(|v| v.as_i64()),
            until_ms: args.get("until_ms").and_then(|v| v.as_i64()),
            entity_id: args
                .get("entity_id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            process_instance_id: args
                .get("process_instance_id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            event_type: args
                .get("event_type")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            limit: Some(
                args.get("limit")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as usize)
                    .unwrap_or(self.config.max_context_evidence)
                    .min(MAX_QUERY_LIMIT),
            ),
            ..Default::default()
        };
        let events = self.store.query_events(&filter)?;
        // Optional free-text narrowing over payloads, applied after the
        // indexed filter so it stays bounded.
        let events: Vec<EventEnvelope> = match args.get("contains").and_then(|v| v.as_str()) {
            Some(needle) => events
                .into_iter()
                .filter(|e| value_contains(&e.payload, needle) || e.entity_id == needle)
                .collect(),
            None => events,
        };
        Ok(json!({"events": events, "count": events.len()}))
    }

    fn get_process_timeline(&self, args: &Value) -> Result<Value> {
        let id = self.arg_str(args, "process_instance_id")?;
        let mut events = self.events_for_process(id)?;
        events.sort_by_key(|e| e.occurred_at);
        Ok(json!({
            "process_instance_id": id,
            "timeline": events.iter().map(evidence_item).collect::<Vec<_>>()
        }))
    }

    fn investigate_entity(&self, args: &Value) -> Result<Value> {
        let entity_id = self.arg_str(args, "entity_id")?;
        let context = ContextBuilder::new(self.store, self.config.clone()).build(Selection {
            entity_id: Some(entity_id.to_string()),
            process_instance_id: args
                .get("process_instance_id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            start_ms: args.get("since_ms").and_then(|v| v.as_i64()),
            end_ms: args.get("until_ms").and_then(|v| v.as_i64()),
        })?;
        Ok(serde_json::to_value(context).unwrap_or(Value::Null))
    }

    fn compare_process_behavior(&self, args: &Value) -> Result<Value> {
        // Without a stored baseline this reports observed behaviour
        // statistics and says so; baseline comparison proper lives in the
        // detection engine. A stored baseline record, when present, is
        // returned verbatim for the caller/model to compare against.
        let id = self.arg_str(args, "process_instance_id")?;
        let events = self.events_for_process(id)?;
        let mut cpu_samples: Vec<f64> = Vec::new();
        let mut destinations: Vec<String> = Vec::new();
        let mut event_types: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for event in &events {
            *event_types.entry(event.event_type.clone()).or_default() += 1;
            if let Some(cpu) = event.payload.get("cpu_percent").and_then(|v| v.as_f64()) {
                cpu_samples.push(cpu);
            }
            if let Some(addr) = event.payload.get("remote_addr").and_then(|v| v.as_str()) {
                if !destinations.contains(&addr.to_string()) {
                    destinations.push(addr.to_string());
                }
            }
        }
        let baseline = self.store.get_record("baselines", id)?;
        Ok(json!({
            "process_instance_id": id,
            "event_count": events.len(),
            "event_types": event_types,
            "cpu_percent": {
                "samples": cpu_samples.len(),
                "mean": if cpu_samples.is_empty() { None } else {
                    Some(cpu_samples.iter().sum::<f64>() / cpu_samples.len() as f64)
                },
                "max": cpu_samples.iter().cloned().fold(None::<f64>, |acc, v| {
                    Some(acc.map(|a| a.max(v)).unwrap_or(v))
                }),
            },
            "observed_destinations": destinations,
            "stored_baseline": baseline,
            "note": if baseline.is_none() {
                "no stored baseline for this process; statistics describe observed behaviour only"
            } else {
                "compare observed statistics with stored_baseline; deviation is not proof of harmful intent"
            }
        }))
    }

    fn get_system_resource_history(&self, args: &Value) -> Result<Value> {
        let filter = EventFilter {
            since_ms: args.get("since_ms").and_then(|v| v.as_i64()),
            until_ms: args.get("until_ms").and_then(|v| v.as_i64()),
            process_instance_id: args
                .get("process_instance_id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            event_type: Some(ei_common::event_types::RESOURCE_SAMPLE.to_string()),
            limit: Some(self.config.max_tool_events.min(MAX_QUERY_LIMIT)),
            ..Default::default()
        };
        let mut events = self.store.query_events(&filter)?;
        events.sort_by_key(|e| e.occurred_at);
        let samples: Vec<Value> = events
            .iter()
            .map(|e| {
                json!({
                    "evidence_id": e.event_id,
                    "occurred_at_ms": e.occurred_at,
                    "entity_id": e.entity_id,
                    "cpu_percent": e.payload.get("cpu_percent"),
                    "memory_bytes": e.payload.get("memory_bytes"),
                })
            })
            .collect();
        Ok(json!({"samples": samples, "count": samples.len()}))
    }
}

fn tool_description(name: &str) -> &'static str {
    match name {
        "get_process_details" => "Stored details for one process instance",
        "get_process_tree" => "Process instance and its descendants",
        "get_process_connections" => "Connections attributed to a process instance",
        "get_process_file_activity" => "File activity records/events for a process",
        "get_dns_history" => "DNS observation records/events",
        "get_socket_details" => "One connection/socket record by id",
        "get_flow_statistics" => "Aggregate byte/protocol statistics over connections",
        "search_events" => "Search stored events by entity/process/type/time/text",
        "get_process_timeline" => "Evidence timeline for a process instance",
        "investigate_entity" => "Build an evidence context for an entity",
        "compare_process_behavior" => "Observed behaviour statistics vs stored baseline",
        "get_system_resource_history" => "Resource samples over time",
        _ => "Read-only telemetry tool",
    }
}

/// Convenience: answer a question with a provider, grounded in a built
/// context, and validate the answer's citations before returning it.
pub fn answer_question(
    provider: &dyn Provider,
    context: &AiContext,
    question: &str,
) -> Result<(String, ValidationReport)> {
    let prompt = PromptGenerator::generate(context, question);
    let answer = provider.chat(&[
        ChatMessage::system(
            "You analyze endpoint telemetry. Cite evidence ids for every claim; \
             never invent data; deviation is not proof of harmful intent.",
        ),
        ChatMessage::user(prompt),
    ])?;
    let report = EvidenceValidator::validate(&answer, context);
    Ok((answer, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ei_common::{ConnectionRecord, ProcessInstance};

    fn store_with_data() -> EventStore {
        let store = EventStore::open_in_memory().unwrap();
        let mut parent = ProcessInstance::new("proc-1", 100, "app.exe", 1_000);
        parent.path = Some("C:\\Users\\alice\\Apps\\app.exe".into());
        let mut child = ProcessInstance::new("proc-2", 200, "helper.exe", 2_000);
        child.parent_instance_id = Some("proc-1".into());
        store.upsert_process_instance(&parent).unwrap();
        store.upsert_process_instance(&child).unwrap();
        let mut conn = ConnectionRecord::new("conn-1", "tcp", "192.168.1.5", 50_000);
        conn.process_instance_id = Some("proc-1".into());
        conn.remote_addr = Some("203.0.113.10".into());
        conn.remote_port = Some(443);
        conn.bytes_sent = 1_000;
        conn.bytes_received = 2_000;
        store.upsert_connection(&conn).unwrap();
        let mut e = EventEnvelope::new(
            "resource.sample",
            "test",
            "test",
            "host-1",
            "process_instance",
            "proc-1",
            json!({"cpu_percent": 42.0, "memory_bytes": 12345}),
        );
        e.event_id = "ev-1".into();
        e.occurred_at = 3_000;
        e.process_instance_id = Some("proc-1".into());
        store.insert_event(&e).unwrap();
        store
            .put_record(
                "dns",
                "dns-1",
                &json!({"process_instance_id": "proc-1", "domain": "example.com"}),
            )
            .unwrap();
        store
    }

    #[test]
    fn redactor_strips_paths_ips_emails_usernames() {
        let config = RedactionConfig::default();
        let out = redact(
            "Process C:\\Users\\alice\\Apps\\app.exe contacted 203.0.113.10 and \
             mailed alice@example.com from /home/alice/docs/report.txt",
            &config,
        );
        assert!(!out.contains("alice"), "{out}");
        assert!(!out.contains("203.0.113.10"), "{out}");
        assert!(out.contains("[ip]"));
        assert!(out.contains("[email]"));
        assert!(out.contains("app.exe"), "file name kept: {out}");
        assert!(out.contains("report.txt"), "file name kept: {out}");
        // Version strings are not IPs.
        assert!(redact("version 1.2.3 released", &config).contains("1.2.3"));
    }

    #[test]
    fn cloud_adapter_requires_consent_before_network() {
        let cloud = CloudAdapter::new(
            "https://example.invalid",
            "model",
            None,
            false,
            RedactionConfig::default(),
            AiConfig::default(),
        );
        let err = cloud.chat(&[ChatMessage::user("hi")]).unwrap_err();
        assert!(matches!(err, AiError::ConsentRequired));
        let unconfigured = CloudAdapter::new(
            "",
            "model",
            None,
            true,
            RedactionConfig::default(),
            AiConfig::default(),
        );
        assert!(matches!(
            unconfigured.chat(&[ChatMessage::user("hi")]).unwrap_err(),
            AiError::CloudNotConfigured
        ));
    }

    #[test]
    fn endpoint_url_joining() {
        assert_eq!(
            chat_completions_url("http://127.0.0.1:11434"),
            "http://127.0.0.1:11434/v1/chat/completions"
        );
        assert_eq!(
            chat_completions_url("http://127.0.0.1:8080/v1/"),
            "http://127.0.0.1:8080/v1/chat/completions"
        );
        assert_eq!(
            chat_completions_url("https://api.example.com/v1/chat/completions"),
            "https://api.example.com/v1/chat/completions"
        );
    }

    #[test]
    fn context_prompt_and_validator_grounding() {
        let store = store_with_data();
        let context = ContextBuilder::new(&store, AiConfig::default())
            .build(Selection {
                process_instance_id: Some("proc-1".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(context.timeline.len(), 1);
        assert_eq!(context.connections.len(), 1);
        assert_eq!(context.dns_observations.len(), 1);

        let prompt = PromptGenerator::generate(&context, "Why is CPU high?");
        assert!(prompt.contains("[evidence:ev-1]"));
        assert!(prompt.contains("Why is CPU high?"));
        assert!(prompt.contains("Known limitations"));

        let grounded = EvidenceValidator::validate(
            "CPU reached 42 percent in the sample [evidence:ev-1].",
            &context,
        );
        assert!(grounded.is_grounded, "{grounded:?}");

        let invented = EvidenceValidator::validate(
            "CPU reached 42 percent in the sample [evidence:nope]. \
             The process also deleted many important files yesterday.",
            &context,
        );
        assert!(!invented.is_grounded);
        assert_eq!(invented.unknown_ids, vec!["nope".to_string()]);
        assert_eq!(invented.uncited_sentences.len(), 1);
    }

    #[test]
    fn tool_registry_is_read_only_and_functional() {
        // Enforcement by absence: no forbidden tool is registered.
        for forbidden in FORBIDDEN_TOOLS {
            assert!(!READ_ONLY_TOOLS.contains(forbidden), "{forbidden}");
        }
        let store = store_with_data();
        let registry = ToolRegistry::new(&store, AiConfig::default());
        for forbidden in FORBIDDEN_TOOLS {
            assert!(registry.call(forbidden, &json!({})).is_err());
        }
        let details = registry
            .call(
                "get_process_details",
                &json!({"process_instance_id": "proc-1"}),
            )
            .unwrap();
        assert_eq!(details["found"], json!(true));
        let tree = registry
            .call(
                "get_process_tree",
                &json!({"process_instance_id": "proc-1"}),
            )
            .unwrap();
        assert_eq!(tree["processes"].as_array().unwrap().len(), 2);
        let flow = registry.call("get_flow_statistics", &json!({})).unwrap();
        assert_eq!(flow["total_bytes_sent"], json!(1000));
        let dns = registry
            .call("get_dns_history", &json!({"process_instance_id": "proc-1"}))
            .unwrap();
        assert_eq!(dns["records"].as_array().unwrap().len(), 1);
        let history = registry
            .call("get_system_resource_history", &json!({}))
            .unwrap();
        assert_eq!(history["count"], json!(1));
        let search = registry
            .call("search_events", &json!({"event_type": "resource.sample"}))
            .unwrap();
        assert_eq!(search["count"], json!(1));
        let compare = registry
            .call(
                "compare_process_behavior",
                &json!({"process_instance_id": "proc-1"}),
            )
            .unwrap();
        assert_eq!(compare["cpu_percent"]["mean"], json!(42.0));
        // Every registered tool is callable with minimal args or a clear
        // argument error — never a panic.
        for name in READ_ONLY_TOOLS {
            let _ = registry.call(
                name,
                &json!({
                    "process_instance_id": "proc-1",
                    "entity_id": "proc-1",
                    "connection_id": "conn-1"
                }),
            );
        }
    }

    #[test]
    fn intent_routing_english_and_arabic() {
        assert_eq!(
            route_intent("Why did memory usage rise?"),
            Intent::ExplainResourceUsage
        );
        assert_eq!(
            route_intent("لماذا ارتفع استهلاك الذاكرة؟"),
            Intent::ExplainResourceUsage
        );
        assert_eq!(
            route_intent("What external connections does it have?"),
            Intent::NetworkConnections
        );
        assert_eq!(
            route_intent("هل يوجد نشاط غير معتاد؟"),
            Intent::UnusualActivity
        );
        assert_eq!(route_intent("Hello there"), Intent::GeneralQuestion);
    }

    struct FakeProvider;
    impl Provider for FakeProvider {
        fn name(&self) -> &str {
            "fake"
        }
        fn chat(&self, _messages: &[ChatMessage]) -> Result<String> {
            Ok("CPU was 42 percent in the only sample [evidence:ev-1].".into())
        }
    }

    #[test]
    fn answer_question_validates_citations() {
        let store = store_with_data();
        let context = ContextBuilder::new(&store, AiConfig::default())
            .build(Selection {
                process_instance_id: Some("proc-1".into()),
                ..Default::default()
            })
            .unwrap();
        let (answer, report) = answer_question(&FakeProvider, &context, "CPU?").unwrap();
        assert!(answer.contains("42"));
        assert!(report.is_grounded);
    }
}
