//! Behavioural baselines & anomaly detection (SOURCE_OF_TRUTH §10.1,
//! §10.3, §10.4, §10.6).
//!
//! A detection means "this differs from the observed baseline" — nothing
//! more. Detections are never labelled as harmful, every detection links
//! the evidence event ids that produced it, and explanations state what
//! was observed, what the baseline was, and what data was unavailable.
//! The engine is pure: events + baselines + thresholds in, detections out.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ei_common::EventEnvelope;
use serde::{Deserialize, Serialize};

/// Thresholds. Defaults are starting points to tune on reference machines
/// (§17: targets are measured, not guaranteed); each is named and
/// justified rather than buried in rule code (§6).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectionConfig {
    /// Resource deviation, in baseline standard deviations, that counts as
    /// unusual. 3σ ≈ outside 99.7% of a normal distribution.
    pub resource_zscore_threshold: f64,
    /// Minimum baseline samples before resource rules may fire; below this
    /// the baseline is too thin to judge. 20 samples.
    pub min_baseline_samples: usize,
    /// Absolute CPU floor (%) for the resource rule, so a jump from 0.1%
    /// to 1% (huge z-score, trivial load) does not page anyone.
    pub cpu_floor_percent: f64,
    /// File events per entity inside `file_activity_window_ms` that count
    /// as abnormal when no baseline rate exists. 200/min is far above
    /// interactive use but below bulk-copy storms.
    pub file_activity_absolute_threshold: usize,
    /// Window for the file-activity rate rule. One minute.
    pub file_activity_window_ms: i64,
    /// Multiplier over the baseline file-event rate (per window) that
    /// counts as abnormal when a baseline rate is known. 5×.
    pub file_activity_rate_multiplier: f64,
    /// Cap on evidence ids attached to one detection (the full set remains
    /// queryable by entity/time; the cap keeps payloads bounded).
    pub max_evidence_ids: usize,
    /// Cap on distinct values kept per baseline set (children, destinations,
    /// …) so a long-lived process cannot grow baselines without bound.
    pub max_baseline_set_size: usize,
}

impl Default for DetectionConfig {
    fn default() -> Self {
        Self {
            resource_zscore_threshold: 3.0,
            min_baseline_samples: 20,
            cpu_floor_percent: 25.0,
            file_activity_absolute_threshold: 200,
            file_activity_window_ms: 60_000,
            file_activity_rate_multiplier: 5.0,
            max_evidence_ids: 100,
            max_baseline_set_size: 1_000,
        }
    }
}

/// Running mean / variance (Welford) for one resource metric.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MetricStats {
    pub count: usize,
    pub mean: f64,
    m2: f64,
    pub max: f64,
}

impl MetricStats {
    pub fn observe(&mut self, value: f64) {
        self.count += 1;
        let delta = value - self.mean;
        self.mean += delta / self.count as f64;
        let delta2 = value - self.mean;
        self.m2 += delta * delta2;
        if value > self.max {
            self.max = value;
        }
    }
    pub fn stddev(&self) -> f64 {
        if self.count < 2 {
            0.0
        } else {
            (self.m2 / (self.count - 1) as f64).sqrt()
        }
    }
    /// Z-score of `value`; `None` when the baseline has no spread to judge
    /// against (a constant metric gives no meaningful deviation scale).
    pub fn zscore(&self, value: f64) -> Option<f64> {
        let sd = self.stddev();
        if sd <= f64::EPSILON {
            None
        } else {
            Some((value - self.mean) / sd)
        }
    }
}

/// Behavioural baseline for one executable (§10.1).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BehavioralBaseline {
    /// Executable identity: image path when known, else process name.
    pub executable_key: String,
    pub sample_count: usize,
    pub cpu_percent: MetricStats,
    pub memory_bytes: MetricStats,
    pub typical_children: BTreeSet<String>,
    pub typical_destinations: BTreeSet<String>,
    pub typical_protocols: BTreeSet<String>,
    pub typical_file_paths: BTreeSet<String>,
    pub typical_services: BTreeSet<String>,
    /// UTC hours of day (0–23) at which execution was observed. Hour-of-day
    /// is timezone-sensitive; UTC is used for determinism and the
    /// limitation is stated in explanations.
    pub typical_execution_hours_utc: BTreeSet<u32>,
    pub typical_exit_codes: BTreeSet<i64>,
    /// Observed file events per minute (mean over the history span).
    pub file_events_per_minute: f64,
    pub first_seen_ms: Option<i64>,
    pub last_seen_ms: Option<i64>,
}

impl BehavioralBaseline {
    pub fn new(executable_key: impl Into<String>) -> Self {
        Self {
            executable_key: executable_key.into(),
            sample_count: 0,
            cpu_percent: MetricStats::default(),
            memory_bytes: MetricStats::default(),
            typical_children: BTreeSet::new(),
            typical_destinations: BTreeSet::new(),
            typical_protocols: BTreeSet::new(),
            typical_file_paths: BTreeSet::new(),
            typical_services: BTreeSet::new(),
            typical_execution_hours_utc: BTreeSet::new(),
            typical_exit_codes: BTreeSet::new(),
            file_events_per_minute: 0.0,
            first_seen_ms: None,
            last_seen_ms: None,
        }
    }

    fn insert_capped(set: &mut BTreeSet<String>, value: &str, cap: usize) {
        if set.len() < cap || set.contains(value) {
            set.insert(value.to_string());
        }
    }

    /// Fold one historical event into the baseline.
    pub fn observe(&mut self, event: &EventEnvelope, config: &DetectionConfig) {
        self.sample_count += 1;
        self.first_seen_ms = Some(
            self.first_seen_ms
                .map(|t| t.min(event.occurred_at))
                .unwrap_or(event.occurred_at),
        );
        self.last_seen_ms = Some(
            self.last_seen_ms
                .map(|t| t.max(event.occurred_at))
                .unwrap_or(event.occurred_at),
        );
        let p = &event.payload;
        if let Some(cpu) = number(p, &["cpu_percent", "cpu"]) {
            self.cpu_percent.observe(cpu);
        }
        if let Some(mem) = number(p, &["memory_bytes", "working_set_bytes"]) {
            self.memory_bytes.observe(mem);
        }
        if let Some(child) = text(p, &["child_name", "child_executable", "child_path"]) {
            Self::insert_capped(
                &mut self.typical_children,
                &child,
                config.max_baseline_set_size,
            );
        }
        if let Some(dest) = destination_of(event) {
            Self::insert_capped(
                &mut self.typical_destinations,
                &dest,
                config.max_baseline_set_size,
            );
        }
        if let Some(proto) = text(p, &["protocol"]) {
            Self::insert_capped(
                &mut self.typical_protocols,
                &proto.to_ascii_lowercase(),
                config.max_baseline_set_size,
            );
        }
        if event.event_type.starts_with("file.") {
            if let Some(path) = text(p, &["path"]).or_else(|| Some(event.entity_id.clone())) {
                // Directory-level typicality: exact paths churn, folders recur.
                Self::insert_capped(
                    &mut self.typical_file_paths,
                    &parent_dir(&path),
                    config.max_baseline_set_size,
                );
            }
        }
        if event.entity_type == "service" || event.event_type.starts_with("service.") {
            Self::insert_capped(
                &mut self.typical_services,
                &event.entity_id,
                config.max_baseline_set_size,
            );
        }
        if event.event_type == ei_common::event_types::PROCESS_CREATED {
            self.typical_execution_hours_utc
                .insert(hour_utc(event.occurred_at));
        }
        if event.event_type == ei_common::event_types::PROCESS_EXITED {
            if let Some(code) = integer(p, &["exit_code", "exit_status"]) {
                self.typical_exit_codes.insert(code);
            }
        }
    }
}

/// Build baselines for every executable seen in `history`, keyed by
/// executable identity. Events whose executable cannot be identified are
/// grouped under their entity id rather than dropped silently.
pub fn build_baselines(
    history: &[EventEnvelope],
    config: &DetectionConfig,
) -> HashMap<String, BehavioralBaseline> {
    let mut baselines: HashMap<String, BehavioralBaseline> = HashMap::new();
    let mut file_event_counts: HashMap<String, usize> = HashMap::new();
    for event in history {
        let key = executable_key_of(event);
        if event.event_type.starts_with("file.") {
            *file_event_counts.entry(key.clone()).or_default() += 1;
        }
        baselines
            .entry(key.clone())
            .or_insert_with(|| BehavioralBaseline::new(key))
            .observe(event, config);
    }
    for (key, baseline) in baselines.iter_mut() {
        let span_ms = match (baseline.first_seen_ms, baseline.last_seen_ms) {
            (Some(first), Some(last)) if last > first => (last - first) as f64,
            _ => 0.0,
        };
        let count = file_event_counts.get(key).copied().unwrap_or(0) as f64;
        baseline.file_events_per_minute = if span_ms > 0.0 {
            count / (span_ms / 60_000.0)
        } else {
            0.0
        };
    }
    baselines
}

/// Executable identity for an event: payload image path / executable /
/// process name, else the entity id.
pub fn executable_key_of(event: &EventEnvelope) -> String {
    // For file events, payload "path" is the *file*, not the executable;
    // using it would put every file in its own group and defeat rate rules.
    let keys: &[&str] = if event.event_type.starts_with("file.") {
        &[
            "executable_path",
            "image_path",
            "executable",
            "process_name",
        ]
    } else {
        &[
            "executable_path",
            "image_path",
            "path",
            "executable",
            "process_name",
            "name",
        ]
    };
    text(&event.payload, keys).unwrap_or_else(|| event.entity_id.clone())
}

fn destination_of(event: &EventEnvelope) -> Option<String> {
    let p = &event.payload;
    if let Some(dest) = text(p, &["destination", "remote_endpoint", "domain", "hostname"]) {
        return Some(dest);
    }
    let addr = text(p, &["remote_addr", "remote_address", "dst_addr"])?;
    match integer(p, &["remote_port", "dst_port"]) {
        Some(port) => Some(format!("{addr}:{port}")),
        None => Some(addr),
    }
}

fn parent_dir(path: &str) -> String {
    let trimmed = path.trim_end_matches(['\\', '/']);
    match trimmed.rfind(['\\', '/']) {
        Some(idx) => trimmed[..idx].to_string(),
        None => trimmed.to_string(),
    }
}

/// UTC hour of day for an epoch-ms timestamp (pure arithmetic).
pub fn hour_utc(epoch_ms: i64) -> u32 {
    let hours = epoch_ms.div_euclid(3_600_000);
    hours.rem_euclid(24) as u32
}

fn number(payload: &serde_json::Value, keys: &[&str]) -> Option<f64> {
    keys.iter()
        .find_map(|k| payload.get(*k).and_then(|v| v.as_f64()))
}
fn integer(payload: &serde_json::Value, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .find_map(|k| payload.get(*k).and_then(|v| v.as_i64()))
}
fn text(payload: &serde_json::Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| payload.get(*k).and_then(|v| v.as_str()))
        .map(|s| s.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FalsePositiveFeedback {
    pub marked_false_positive: bool,
    pub note: Option<String>,
    pub recorded_at_ms: Option<i64>,
}

/// One detection (§10.4). Deviation from baseline only — no claim about
/// intent or harm is made anywhere in this type.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Detection {
    pub id: String,
    pub rule_id: String,
    pub severity: Severity,
    /// Confidence that the deviation is real (not that it is harmful).
    pub confidence: f64,
    pub first_seen_ms: i64,
    pub last_seen_ms: i64,
    pub affected_entities: Vec<String>,
    pub evidence_ids: Vec<String>,
    pub explanation: String,
    pub recommended_investigation: String,
    pub false_positive_feedback: Option<FalsePositiveFeedback>,
}

impl Detection {
    pub fn to_event(&self, host_id: &str, source_id: &str) -> EventEnvelope {
        let mut e = EventEnvelope::new(
            ei_common::event_types::DETECTION_RAISED,
            source_id,
            "detection-engine",
            host_id,
            ei_common::entity_kinds::DETECTION,
            self.id.clone(),
            serde_json::to_value(self).unwrap_or(serde_json::Value::Null),
        );
        e.occurred_at = self.first_seen_ms;
        e.observed_at = self.last_seen_ms;
        e.attribution = ei_common::Attribution::Inferred;
        e.confidence = self.confidence;
        e.is_estimated = true;
        e
    }
}

struct DetectionBuilder {
    rule_id: &'static str,
    entity: String,
    severity: Severity,
    confidence: f64,
    first_seen_ms: i64,
    last_seen_ms: i64,
    evidence_ids: Vec<String>,
    explanation: String,
    recommended_investigation: String,
}

impl DetectionBuilder {
    fn add_evidence(&mut self, event: &EventEnvelope, cap: usize) {
        self.first_seen_ms = self.first_seen_ms.min(event.occurred_at);
        self.last_seen_ms = self.last_seen_ms.max(event.occurred_at);
        if self.evidence_ids.len() < cap && !self.evidence_ids.contains(&event.event_id) {
            self.evidence_ids.push(event.event_id.clone());
        }
    }
    fn build(self) -> Detection {
        Detection {
            id: uuid::Uuid::new_v4().to_string(),
            rule_id: self.rule_id.to_string(),
            severity: self.severity,
            confidence: self.confidence.clamp(0.0, 1.0),
            first_seen_ms: self.first_seen_ms,
            last_seen_ms: self.last_seen_ms,
            affected_entities: vec![self.entity],
            evidence_ids: self.evidence_ids,
            explanation: self.explanation,
            recommended_investigation: self.recommended_investigation,
            false_positive_feedback: None,
        }
    }
}

/// Evaluate events against baselines. Events for executables with no
/// baseline only trigger baseline-independent rules (file-activity rate,
/// abnormal termination with a non-zero exit code is still reported at low
/// confidence because first sightings deserve a look, not an accusation).
pub fn evaluate(
    events: &[EventEnvelope],
    baselines: &HashMap<String, BehavioralBaseline>,
    config: &DetectionConfig,
) -> Vec<Detection> {
    // Group by (rule, entity) so repeated observations merge into one
    // detection with many evidence ids instead of flooding the user.
    let mut builders: BTreeMap<(String, String), DetectionBuilder> = BTreeMap::new();
    let push = |builders: &mut BTreeMap<(String, String), DetectionBuilder>,
                builder: DetectionBuilder,
                event: &EventEnvelope| {
        let key = (builder.rule_id.to_string(), builder.entity.clone());
        match builders.get_mut(&key) {
            Some(existing) => {
                existing.add_evidence(event, config.max_evidence_ids);
                if builder.severity > existing.severity {
                    existing.severity = builder.severity;
                }
                existing.confidence = existing.confidence.max(builder.confidence);
            }
            None => {
                let mut b = builder;
                b.add_evidence(event, config.max_evidence_ids);
                builders.insert(key, b);
            }
        }
    };

    for event in events {
        let key = executable_key_of(event);
        let baseline = baselines.get(&key);
        let p = &event.payload;

        // Rule: unusual resource usage.
        if let (Some(b), Some(cpu)) = (baseline, number(p, &["cpu_percent", "cpu"])) {
            if b.cpu_percent.count >= config.min_baseline_samples && cpu >= config.cpu_floor_percent
            {
                if let Some(z) = b.cpu_percent.zscore(cpu) {
                    if z >= config.resource_zscore_threshold {
                        push(
                            &mut builders,
                            DetectionBuilder {
                                rule_id: "unusual_resource_usage",
                                entity: key.clone(),
                                severity: if z >= config.resource_zscore_threshold * 2.0 {
                                    Severity::High
                                } else {
                                    Severity::Medium
                                },
                                confidence: 0.8,
                                first_seen_ms: event.occurred_at,
                                last_seen_ms: event.occurred_at,
                                evidence_ids: vec![],
                                explanation: format!(
                                    "Observed CPU {cpu:.1}% for {key}; baseline mean {:.1}% \
                                     (stddev {:.1}%, {} samples), deviation {z:.1} standard \
                                     deviations. This is a deviation from observed history, \
                                     not evidence of harmful intent; updates, scans and \
                                     workload changes are common benign causes.",
                                    b.cpu_percent.mean,
                                    b.cpu_percent.stddev(),
                                    b.cpu_percent.count
                                ),
                                recommended_investigation:
                                    "Open the process timeline around the evidence events and \
                                     compare child processes, file and network activity."
                                        .to_string(),
                            },
                            event,
                        );
                    }
                }
            }
        }

        // Rule: unexpected network destination / protocol.
        if let Some(dest) = destination_of(event) {
            if let Some(b) = baseline {
                if !b.typical_destinations.is_empty() && !b.typical_destinations.contains(&dest) {
                    push(
                        &mut builders,
                        DetectionBuilder {
                            rule_id: "unexpected_network_destination",
                            entity: key.clone(),
                            severity: Severity::Medium,
                            confidence: 0.7,
                            first_seen_ms: event.occurred_at,
                            last_seen_ms: event.occurred_at,
                            evidence_ids: vec![],
                            explanation: format!(
                                "{key} contacted destination {dest}, which is not among the \
                                 {} destination(s) in its baseline. New destinations also \
                                 occur after updates, CDN changes and configuration edits.",
                                b.typical_destinations.len()
                            ),
                            recommended_investigation:
                                "Check DNS history and the connection timeline for this \
                                 process; confirm whether the destination matches a known \
                                 service the application uses."
                                    .to_string(),
                        },
                        event,
                    );
                }
            }
        }

        // Rule: unusual child process.
        if let Some(child) = text(p, &["child_name", "child_executable", "child_path"]) {
            if let Some(b) = baseline {
                if !b.typical_children.is_empty() && !b.typical_children.contains(&child) {
                    push(
                        &mut builders,
                        DetectionBuilder {
                            rule_id: "unusual_child_process",
                            entity: key.clone(),
                            severity: Severity::Medium,
                            confidence: 0.7,
                            first_seen_ms: event.occurred_at,
                            last_seen_ms: event.occurred_at,
                            evidence_ids: vec![],
                            explanation: format!(
                                "{key} started child process {child}, not seen among its {} \
                                 typical child process(es) in the baseline.",
                                b.typical_children.len()
                            ),
                            recommended_investigation:
                                "Inspect the child process tree, its command line and signer, \
                                 and what triggered the parent at that time."
                                    .to_string(),
                        },
                        event,
                    );
                }
            }
        }

        // Rule: unexpected service change.
        if event.event_type.starts_with("service.")
            && (event.event_type.contains("started")
                || event.event_type.contains("stopped")
                || event.event_type.contains("config_changed")
                || event.event_type.contains("appeared"))
        {
            let known = baseline
                .map(|b| b.typical_services.contains(&event.entity_id))
                .unwrap_or(false);
            if !known {
                push(
                    &mut builders,
                    DetectionBuilder {
                        rule_id: "unexpected_service_change",
                        entity: event.entity_id.clone(),
                        severity: Severity::Low,
                        confidence: 0.6,
                        first_seen_ms: event.occurred_at,
                        last_seen_ms: event.occurred_at,
                        evidence_ids: vec![],
                        explanation: format!(
                            "Service {} changed ({}) and is not in the known-services \
                             baseline. Installers and Windows Update routinely change \
                             services; correlate with recent installs before concluding \
                             anything.",
                            event.entity_id, event.event_type
                        ),
                        recommended_investigation:
                            "Review the service binary path, start type change and the \
                             timeline of installs/updates around the evidence events."
                                .to_string(),
                    },
                    event,
                );
            }
        }

        // Rule: unusual execution pattern (hour of day, UTC).
        if event.event_type == ei_common::event_types::PROCESS_CREATED {
            if let Some(b) = baseline {
                let hour = hour_utc(event.occurred_at);
                if !b.typical_execution_hours_utc.is_empty()
                    && !b.typical_execution_hours_utc.contains(&hour)
                {
                    push(
                        &mut builders,
                        DetectionBuilder {
                            rule_id: "unusual_execution_pattern",
                            entity: key.clone(),
                            severity: Severity::Low,
                            confidence: 0.5,
                            first_seen_ms: event.occurred_at,
                            last_seen_ms: event.occurred_at,
                            evidence_ids: vec![],
                            explanation: format!(
                                "{key} started at UTC hour {hour}, outside its baseline \
                                 execution hours {:?}. Hours are compared in UTC; local \
                                 timezone and schedule changes can explain this.",
                                b.typical_execution_hours_utc
                            ),
                            recommended_investigation:
                                "Check scheduled tasks and what launched the process \
                                 (parent process) at that time."
                                    .to_string(),
                        },
                        event,
                    );
                }
            }
        }

        // Rule: unexpected termination.
        if event.event_type == ei_common::event_types::PROCESS_EXITED {
            let code = integer(p, &["exit_code", "exit_status"]);
            let abnormal_flag = p
                .get("abnormal_termination")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let unexpected_code = match (code, baseline) {
                (Some(c), Some(b)) => {
                    !b.typical_exit_codes.is_empty() && !b.typical_exit_codes.contains(&c)
                }
                (Some(c), None) => c != 0,
                _ => false,
            };
            if abnormal_flag || unexpected_code {
                push(
                    &mut builders,
                    DetectionBuilder {
                        rule_id: "unexpected_termination",
                        entity: key.clone(),
                        severity: Severity::Low,
                        confidence: if abnormal_flag { 0.7 } else { 0.5 },
                        first_seen_ms: event.occurred_at,
                        last_seen_ms: event.occurred_at,
                        evidence_ids: vec![],
                        explanation: format!(
                            "{key} terminated with exit code {:?}{}, which differs from \
                             its baseline exit codes. Crashes, forced stops and resource \
                             pressure are common causes.",
                            code,
                            if abnormal_flag {
                                " and was flagged as abnormally terminated"
                            } else {
                                ""
                            }
                        ),
                        recommended_investigation:
                            "Look at resource usage and system events immediately before \
                             the exit; check Windows Error Reporting for a crash record."
                                .to_string(),
                    },
                    event,
                );
            }
        }
    }

    // Rule: abnormal file activity rate (windowed, per entity).
    let mut file_events: BTreeMap<String, Vec<&EventEnvelope>> = BTreeMap::new();
    for event in events.iter().filter(|e| e.event_type.starts_with("file.")) {
        file_events
            .entry(executable_key_of(event))
            .or_default()
            .push(event);
    }
    for (key, mut evs) in file_events {
        evs.sort_by_key(|e| e.occurred_at);
        // Densest window via two pointers.
        let mut best: Vec<&EventEnvelope> = Vec::new();
        let mut start = 0usize;
        for end in 0..evs.len() {
            while evs[end].occurred_at - evs[start].occurred_at > config.file_activity_window_ms {
                start += 1;
            }
            if end + 1 - start > best.len() {
                best = evs[start..=end].to_vec();
            }
        }
        let baseline_rate = baselines
            .get(&key)
            .map(|b| b.file_events_per_minute)
            .unwrap_or(0.0);
        let window_minutes = config.file_activity_window_ms as f64 / 60_000.0;
        let threshold = if baseline_rate > 0.0 {
            (baseline_rate * window_minutes * config.file_activity_rate_multiplier).max(1.0)
        } else {
            config.file_activity_absolute_threshold as f64
        };
        if (best.len() as f64) > threshold && !best.is_empty() {
            let first = best[0];
            let mut builder = DetectionBuilder {
                rule_id: "abnormal_file_activity",
                entity: key.clone(),
                severity: Severity::Medium,
                confidence: 0.7,
                first_seen_ms: first.occurred_at,
                last_seen_ms: first.occurred_at,
                evidence_ids: vec![],
                explanation: format!(
                    "{} file events attributed to {key} within {} ms, above the \
                     threshold of {threshold:.0} for that window (baseline rate \
                     {baseline_rate:.1}/min). Bulk copies, builds, backups and sync \
                     clients produce similar bursts. File events from the watcher \
                     have unknown process attribution unless a provider supplied it.",
                    best.len(),
                    config.file_activity_window_ms
                ),
                recommended_investigation:
                    "Sample the affected paths, check which process was active in the \
                     window, and confirm whether a copy/build/sync was running."
                        .to_string(),
            };
            for ev in &best {
                builder.add_evidence(ev, config.max_evidence_ids);
            }
            builders.insert(("abnormal_file_activity".to_string(), key), builder);
        }
    }

    builders.into_values().map(|b| b.build()).collect()
}

/// Compare a fresh event set against one baseline and summarize deviations
/// in plain language (used by AI `compare_process_behavior` tooling).
pub fn compare_to_baseline(
    baseline: &BehavioralBaseline,
    events: &[EventEnvelope],
    config: &DetectionConfig,
) -> Vec<String> {
    let mut baselines = HashMap::new();
    baselines.insert(baseline.executable_key.clone(), baseline.clone());
    evaluate(events, &baselines, config)
        .into_iter()
        .map(|d| format!("[{}] {}", d.rule_id, d.explanation))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(id: &str, event_type: &str, at: i64, payload: serde_json::Value) -> EventEnvelope {
        let mut e = EventEnvelope::new(
            event_type,
            "test",
            "test",
            "host-1",
            "process_instance",
            "proc-1",
            payload,
        );
        e.event_id = id.to_string();
        e.occurred_at = at;
        e
    }

    fn history() -> Vec<EventEnvelope> {
        // 30 resource samples around 10% CPU, a known destination/child,
        // execution at UTC hour 10, clean exits.
        let mut out = Vec::new();
        for i in 0..30 {
            out.push(ev(
                &format!("h{i}"),
                "resource.sample",
                36_000_000 + i * 1000, // 10:00 UTC
                serde_json::json!({
                    "executable_path": "C:\\Apps\\app.exe",
                    "cpu_percent": 9.0 + (i % 3) as f64,
                    "memory_bytes": 100_000_000,
                    "remote_addr": "203.0.113.10", "remote_port": 443,
                    "protocol": "tcp",
                    "child_name": "helper.exe"
                }),
            ));
        }
        out.push(ev(
            "hc",
            "process.created",
            36_000_000,
            serde_json::json!({"executable_path": "C:\\Apps\\app.exe"}),
        ));
        out.push(ev(
            "hx",
            "process.exited",
            37_000_000,
            serde_json::json!({"executable_path": "C:\\Apps\\app.exe", "exit_code": 0}),
        ));
        out
    }

    #[test]
    fn baseline_builds_stats_and_sets() {
        let config = DetectionConfig::default();
        let baselines = build_baselines(&history(), &config);
        let b = baselines.get("C:\\Apps\\app.exe").unwrap();
        assert_eq!(b.cpu_percent.count, 30);
        assert!((b.cpu_percent.mean - 10.0).abs() < 0.5);
        assert!(b.typical_destinations.contains("203.0.113.10:443"));
        assert!(b.typical_children.contains("helper.exe"));
        assert!(b.typical_execution_hours_utc.contains(&10));
        assert!(b.typical_exit_codes.contains(&0));
    }

    #[test]
    fn normal_events_produce_no_detections() {
        let config = DetectionConfig::default();
        let baselines = build_baselines(&history(), &config);
        let events = vec![ev(
            "n1",
            "resource.sample",
            36_100_000,
            serde_json::json!({
                "executable_path": "C:\\Apps\\app.exe", "cpu_percent": 11.0,
                "remote_addr": "203.0.113.10", "remote_port": 443,
                "child_name": "helper.exe"
            }),
        )];
        assert!(evaluate(&events, &baselines, &config).is_empty());
    }

    #[test]
    fn anomalies_are_detected_with_evidence_and_no_harm_label() {
        let config = DetectionConfig::default();
        let baselines = build_baselines(&history(), &config);
        let events = vec![
            ev(
                "a1",
                "resource.sample",
                36_200_000,
                serde_json::json!({"executable_path": "C:\\Apps\\app.exe", "cpu_percent": 95.0}),
            ),
            ev(
                "a2",
                "network.connection_opened",
                36_201_000,
                serde_json::json!({
                    "executable_path": "C:\\Apps\\app.exe",
                    "remote_addr": "198.51.100.7", "remote_port": 4444
                }),
            ),
            ev(
                "a3",
                "process.created",
                36_202_000,
                serde_json::json!({
                    "executable_path": "C:\\Apps\\app.exe", "child_name": "powershell.exe"
                }),
            ),
            ev(
                "a4",
                "process.exited",
                36_203_000,
                serde_json::json!({"executable_path": "C:\\Apps\\app.exe", "exit_code": -1073741819}),
            ),
        ];
        let detections = evaluate(&events, &baselines, &config);
        let rules: Vec<&str> = detections.iter().map(|d| d.rule_id.as_str()).collect();
        assert!(rules.contains(&"unusual_resource_usage"), "{rules:?}");
        assert!(
            rules.contains(&"unexpected_network_destination"),
            "{rules:?}"
        );
        assert!(rules.contains(&"unusual_child_process"), "{rules:?}");
        assert!(rules.contains(&"unexpected_termination"), "{rules:?}");
        for d in &detections {
            assert!(!d.evidence_ids.is_empty());
            assert!(!d.explanation.to_lowercase().contains("malicious"));
            assert!(!d.recommended_investigation.is_empty());
            assert!(d.false_positive_feedback.is_none());
        }
        // Detection serializes to an inferred, estimated event.
        let event = detections[0].to_event("host-1", "test");
        assert_eq!(event.event_type, "detection.raised");
        assert!(event.is_estimated);
    }

    #[test]
    fn file_activity_burst_and_service_change() {
        let config = DetectionConfig {
            file_activity_absolute_threshold: 5,
            ..Default::default()
        };
        let baselines = HashMap::new();
        let mut events: Vec<EventEnvelope> = (0..10)
            .map(|i| {
                ev(
                    &format!("f{i}"),
                    "file.modified",
                    1_000 + i * 100,
                    serde_json::json!({"path": format!("C:\\Data\\f{i}.txt")}),
                )
            })
            .collect();
        let mut svc = ev(
            "s1",
            "service.started",
            2_000,
            serde_json::json!({"name": "NewSvc"}),
        );
        svc.entity_type = "service".into();
        svc.entity_id = "NewSvc".into();
        events.push(svc);
        let detections = evaluate(&events, &baselines, &config);
        let rules: Vec<&str> = detections.iter().map(|d| d.rule_id.as_str()).collect();
        assert!(rules.contains(&"abnormal_file_activity"), "{rules:?}");
        assert!(rules.contains(&"unexpected_service_change"), "{rules:?}");
        let burst = detections
            .iter()
            .find(|d| d.rule_id == "abnormal_file_activity")
            .unwrap();
        assert_eq!(burst.evidence_ids.len(), 10);
    }

    #[test]
    fn metric_stats_and_hour_math() {
        let mut stats = MetricStats::default();
        for v in [10.0, 12.0, 14.0] {
            stats.observe(v);
        }
        assert_eq!(stats.mean, 12.0);
        assert!((stats.stddev() - 2.0).abs() < 1e-9);
        assert_eq!(hour_utc(0), 0);
        assert_eq!(hour_utc(36_000_000), 10);
        assert_eq!(hour_utc(-3_600_000), 23);
    }
}
