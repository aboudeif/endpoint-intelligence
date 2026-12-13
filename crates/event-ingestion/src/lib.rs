//! Event ingestion: bounded buffering, deduplication, loss accounting and
//! PID-reuse-safe process identity (plan §7.2, §7.3, §7.4, §8.3).
//!
//! Reliability contract: buffers are bounded; when full, events are dropped
//! *and counted* — loss is measured and surfaced as telemetry-gap events,
//! never silently swallowed (§17 "Event Loss: measured and declared").

use ei_common::{entity_kinds, event_types, Attribution, EventEnvelope, CONFIDENCE_EXACT};
use ei_storage_sqlite::{EventStore, StorageError};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet, VecDeque};
use thiserror::Error;

/// Default bounded-buffer capacity. At the §17 load-test ceiling of
/// 5,000 events/sec this absorbs ~2 s of storage stall; callers normally
/// pass a capacity derived from configuration/profile instead.
pub const DEFAULT_BUFFER_CAPACITY: usize = 10_000;
/// Dedup memory bound as a multiple of buffer capacity: keys are forgotten
/// FIFO beyond this, after which storage-level event_id dedup still applies.
pub const DEDUP_MEMORY_MULTIPLE: usize = 4;
/// Provider label stamped on synthetic gap events.
pub const GAP_EVENT_PROVIDER: &str = "event-ingestion";

#[derive(Debug, Error)]
pub enum IngestionError {
    #[error("event rejected by validation: {0}")]
    Invalid(String),
    #[error("storage error: {0}")]
    Storage(#[from] StorageError),
}

pub type Result<T> = std::result::Result<T, IngestionError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubmitOutcome {
    Accepted,
    /// Same observation already seen (dedup key or event_id match).
    Duplicate,
    /// Buffer full; event dropped and counted as loss.
    DroppedLoss,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IngestionStats {
    pub accepted: u64,
    pub duplicates: u64,
    pub dropped: u64,
    pub rejected: u64,
    pub drained: u64,
    pub buffered: usize,
    pub capacity: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrainStats {
    /// Events taken from the buffer.
    pub drained: usize,
    /// Events newly stored (buffered minus storage-level duplicates).
    pub inserted: usize,
    /// Events storage already had (same event_id).
    pub duplicates: usize,
}

pub struct IngestionPipeline {
    capacity: usize,
    buffer: VecDeque<EventEnvelope>,
    seen_keys: HashSet<String>,
    seen_order: VecDeque<String>,
    stats: IngestionStats,
}

impl IngestionPipeline {
    /// Capacity comes from configuration/profile; 0 is clamped to 1 so a
    /// misconfiguration degrades to heavy loss accounting, not a panic.
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            capacity,
            buffer: VecDeque::with_capacity(capacity.min(DEFAULT_BUFFER_CAPACITY)),
            seen_keys: HashSet::new(),
            seen_order: VecDeque::new(),
            stats: IngestionStats {
                capacity,
                ..Default::default()
            },
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn buffered_len(&self) -> usize {
        self.buffer.len()
    }

    /// Events dropped due to a full buffer, total. This is the number that
    /// must be surfaced to the user / collector health (§7.4).
    pub fn loss_count(&self) -> u64 {
        self.stats.dropped
    }

    pub fn stats(&self) -> IngestionStats {
        IngestionStats {
            buffered: self.buffer.len(),
            capacity: self.capacity,
            ..self.stats
        }
    }

    /// Normalizes, validates, deduplicates and buffers one event.
    /// Invalid events return `Err` and are counted as rejected.
    pub fn submit(&mut self, event: EventEnvelope) -> Result<SubmitOutcome> {
        let event = ei_event_normalizer::normalize(&event);
        if let Err(e) = ei_event_normalizer::validate_strict(&event) {
            self.stats.rejected += 1;
            return Err(IngestionError::Invalid(e.0));
        }
        let key = ei_event_normalizer::dedup_key(&event);
        // Both the content dedup key and the stable event_id identify a
        // re-delivery (§7.3).
        if self.seen_keys.contains(&key) || self.seen_keys.contains(&event.event_id) {
            self.stats.duplicates += 1;
            return Ok(SubmitOutcome::Duplicate);
        }
        if self.buffer.len() >= self.capacity {
            // Not marked seen: a later retry after draining may succeed.
            self.stats.dropped += 1;
            return Ok(SubmitOutcome::DroppedLoss);
        }
        self.remember(key);
        self.remember(event.event_id.clone());
        self.buffer.push_back(event);
        self.stats.accepted += 1;
        Ok(SubmitOutcome::Accepted)
    }

    fn remember(&mut self, key: String) {
        if self.seen_keys.insert(key.clone()) {
            self.seen_order.push_back(key);
            let bound = self.capacity.saturating_mul(DEDUP_MEMORY_MULTIPLE).max(1);
            while self.seen_order.len() > bound {
                if let Some(old) = self.seen_order.pop_front() {
                    self.seen_keys.remove(&old);
                }
            }
        }
    }

    /// Persists all buffered events into the store in one batch. On storage
    /// error the buffer is retained so the caller can retry (at-least-once).
    pub fn drain_into(&mut self, store: &EventStore) -> Result<DrainStats> {
        if self.buffer.is_empty() {
            return Ok(DrainStats::default());
        }
        let events: Vec<EventEnvelope> = self.buffer.iter().cloned().collect();
        let inserted = store.insert_events(&events)?;
        let drained = events.len();
        self.buffer.clear();
        self.stats.drained += drained as u64;
        Ok(DrainStats {
            drained,
            inserted,
            duplicates: drained - inserted,
        })
    }
}

impl Default for IngestionPipeline {
    fn default() -> Self {
        Self::new(DEFAULT_BUFFER_CAPACITY)
    }
}

/// Builds the telemetry-gap event recorded when a source was not recording
/// (plan §7.4): the timeline must show the gap instead of pretending to be
/// complete. Bounds are ordered defensively; duration is in the payload.
pub fn telemetry_gap_event(source_id: &str, from_ms: i64, to_ms: i64) -> EventEnvelope {
    telemetry_gap_event_for_host(source_id, "", from_ms, to_ms)
}

pub fn telemetry_gap_event_for_host(
    source_id: &str,
    host_id: &str,
    from_ms: i64,
    to_ms: i64,
) -> EventEnvelope {
    let (start, end) = if from_ms <= to_ms {
        (from_ms, to_ms)
    } else {
        (to_ms, from_ms)
    };
    EventEnvelope::new(
        event_types::TELEMETRY_GAP,
        source_id,
        GAP_EVENT_PROVIDER,
        host_id,
        entity_kinds::COLLECTOR,
        source_id,
        json!({
            "source_id": source_id,
            "gap_start_ms": start,
            "gap_end_ms": end,
            "duration_ms": end - start,
        }),
    )
    .with_occurred_at(start)
    .with_observed_at(end)
    // The gap itself is a known fact; its contents are unknown (§7.4).
    .with_attribution(Attribution::Exact, CONFIDENCE_EXACT)
    .with_estimated(true)
}

// ---------------------------------------------------------------------------
// Process identity (plan §8.3): PID alone is never an identity.
// ---------------------------------------------------------------------------

/// A resolved process identity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedProcess {
    pub instance_id: String,
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub parent_instance_id: Option<String>,
    pub started_at: i64,
    pub exited_at: Option<i64>,
}

impl ResolvedProcess {
    pub fn is_active(&self) -> bool {
        self.exited_at.is_none()
    }
}

/// Assigns stable process-instance IDs keyed by (pid, started_at). The same
/// PID with a different start time is a *different* instance (PID reuse);
/// re-resolving the same (pid, started_at) while active returns the same ID,
/// and after exit a fresh ID is minted so history is never merged.
#[derive(Debug, Default)]
pub struct EntityResolver {
    by_key: HashMap<(u32, i64), String>,
    by_id: HashMap<String, ResolvedProcess>,
    /// Generation counter per key, for the exited-then-reused-same-ms case.
    generations: HashMap<(u32, i64), u32>,
}

impl EntityResolver {
    pub fn new() -> Self {
        Self::default()
    }

    fn mint_id(pid: u32, started_at_ms: i64, generation: u32) -> String {
        if generation == 0 {
            format!("proc-{pid}-{started_at_ms}")
        } else {
            format!("proc-{pid}-{started_at_ms}-{generation}")
        }
    }

    /// Resolves (creating if needed) the instance for `pid` started at
    /// `started_at_ms`. The parent instance is linked when an active process
    /// with `parent_pid` that started no later than the child is known —
    /// children link to parent *instances*, not PIDs (§8.3).
    pub fn resolve_process(
        &mut self,
        pid: u32,
        started_at_ms: i64,
        parent_pid: Option<u32>,
    ) -> String {
        let key = (pid, started_at_ms);
        if let Some(existing) = self.by_key.get(&key) {
            if self.by_id.get(existing).is_some_and(|p| p.is_active()) {
                return existing.clone();
            }
        }
        let generation = {
            let g = self.generations.entry(key).or_insert(0);
            let current = *g;
            *g += 1;
            current
        };
        let instance_id = Self::mint_id(pid, started_at_ms, generation);
        let parent_instance_id = parent_pid
            .filter(|&pp| pp != pid)
            .and_then(|pp| self.find_parent(pp, started_at_ms));
        self.by_id.insert(
            instance_id.clone(),
            ResolvedProcess {
                instance_id: instance_id.clone(),
                pid,
                parent_pid,
                parent_instance_id,
                started_at: started_at_ms,
                exited_at: None,
            },
        );
        self.by_key.insert(key, instance_id.clone());
        instance_id
    }

    fn find_parent(&self, parent_pid: u32, child_started_at: i64) -> Option<String> {
        self.by_id
            .values()
            .filter(|p| p.pid == parent_pid && p.started_at <= child_started_at)
            .filter(|p| p.exited_at.is_none_or(|exited| exited >= child_started_at))
            .max_by_key(|p| p.started_at)
            .map(|p| p.instance_id.clone())
    }

    /// Marks an instance exited. Returns false for unknown/already-exited IDs.
    pub fn mark_exited(&mut self, instance_id: &str, exited_at_ms: i64) -> bool {
        match self.by_id.get_mut(instance_id) {
            Some(p) if p.exited_at.is_none() => {
                p.exited_at = Some(exited_at_ms);
                true
            }
            _ => false,
        }
    }

    /// Marks the active instance for `pid` (if any) exited.
    pub fn mark_exited_by_pid(&mut self, pid: u32, exited_at_ms: i64) -> Option<String> {
        let id = self.lookup_active_by_pid(pid)?;
        self.mark_exited(&id, exited_at_ms).then_some(id)
    }

    pub fn lookup(&self, instance_id: &str) -> Option<&ResolvedProcess> {
        self.by_id.get(instance_id)
    }

    pub fn parent_of(&self, instance_id: &str) -> Option<&str> {
        self.by_id.get(instance_id)?.parent_instance_id.as_deref()
    }

    pub fn is_active(&self, instance_id: &str) -> bool {
        self.by_id.get(instance_id).is_some_and(|p| p.is_active())
    }

    /// The currently active instance for a PID, if known. With PID reuse
    /// this returns the newest live instance, never an exited one.
    pub fn lookup_active_by_pid(&self, pid: u32) -> Option<String> {
        self.by_id
            .values()
            .filter(|p| p.pid == pid && p.is_active())
            .max_by_key(|p| p.started_at)
            .map(|p| p.instance_id.clone())
    }

    /// All known instances (active and exited), oldest first.
    pub fn all(&self) -> Vec<&ResolvedProcess> {
        let mut out: Vec<&ResolvedProcess> = self.by_id.values().collect();
        out.sort_by_key(|p| (p.started_at, p.pid));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(id: &str, occurred_at: i64) -> EventEnvelope {
        let mut e = EventEnvelope::new(
            event_types::PROCESS_CREATED,
            "etw",
            "kernel",
            "host-1",
            entity_kinds::PROCESS_INSTANCE,
            "proc-1",
            json!({"pid": 7}),
        )
        .with_occurred_at(occurred_at);
        e.event_id = id.to_string();
        e
    }

    #[test]
    fn dedup_by_content_and_event_id() {
        let mut pipe = IngestionPipeline::new(10);
        assert_eq!(
            pipe.submit(event("e1", 100)).unwrap(),
            SubmitOutcome::Accepted
        );
        // Same content, new delivery id -> duplicate.
        assert_eq!(
            pipe.submit(event("e2", 100)).unwrap(),
            SubmitOutcome::Duplicate
        );
        // Same id, different content -> duplicate.
        assert_eq!(
            pipe.submit(event("e1", 999)).unwrap(),
            SubmitOutcome::Duplicate
        );
        assert_eq!(pipe.stats().duplicates, 2);
        assert_eq!(pipe.buffered_len(), 1);
    }

    #[test]
    fn bounded_buffer_counts_loss_and_allows_retry() {
        let mut pipe = IngestionPipeline::new(2);
        assert_eq!(
            pipe.submit(event("e1", 100)).unwrap(),
            SubmitOutcome::Accepted
        );
        assert_eq!(
            pipe.submit(event("e2", 200)).unwrap(),
            SubmitOutcome::Accepted
        );
        assert_eq!(
            pipe.submit(event("e3", 300)).unwrap(),
            SubmitOutcome::DroppedLoss
        );
        assert_eq!(pipe.loss_count(), 1);
        let store = EventStore::open_in_memory().unwrap();
        let drained = pipe.drain_into(&store).unwrap();
        assert_eq!(
            drained,
            DrainStats {
                drained: 2,
                inserted: 2,
                duplicates: 0
            }
        );
        // The dropped event was not marked seen, so retrying succeeds.
        assert_eq!(
            pipe.submit(event("e3", 300)).unwrap(),
            SubmitOutcome::Accepted
        );
        assert_eq!(pipe.drain_into(&store).unwrap().inserted, 1);
        assert_eq!(store.count_events().unwrap(), 3);
    }

    #[test]
    fn invalid_events_are_rejected_and_counted() {
        let mut pipe = IngestionPipeline::new(10);
        let mut bad = event("bad", 100);
        bad.confidence = 2.0;
        assert!(pipe.submit(bad).is_err());
        assert_eq!(pipe.stats().rejected, 1);
        assert_eq!(pipe.buffered_len(), 0);
    }

    #[test]
    fn gap_event_describes_the_gap() {
        let gap = telemetry_gap_event("etw", 5_000, 1_000);
        assert_eq!(gap.event_type, event_types::TELEMETRY_GAP);
        assert_eq!(gap.payload["gap_start_ms"], 1_000);
        assert_eq!(gap.payload["gap_end_ms"], 5_000);
        assert_eq!(gap.payload["duration_ms"], 4_000);
        assert!(gap.is_estimated);
    }

    #[test]
    fn pid_reuse_gets_distinct_instances() {
        let mut resolver = EntityResolver::new();
        let first = resolver.resolve_process(42, 1_000, None);
        // Same pid + start while active: same instance.
        assert_eq!(resolver.resolve_process(42, 1_000, None), first);
        assert!(resolver.mark_exited(&first, 2_000));
        // PID reused later: different instance, history not merged.
        let second = resolver.resolve_process(42, 3_000, None);
        assert_ne!(first, second);
        assert_eq!(
            resolver.lookup_active_by_pid(42).as_deref(),
            Some(second.as_str())
        );
        assert!(!resolver.is_active(&first));
        // Even identical (pid, started_at) after exit mints a fresh ID.
        assert!(resolver.mark_exited(&second, 4_000));
        let third = resolver.resolve_process(42, 3_000, None);
        assert_ne!(second, third);
    }

    #[test]
    fn children_link_to_parent_instances() {
        let mut resolver = EntityResolver::new();
        let parent = resolver.resolve_process(10, 1_000, None);
        let child = resolver.resolve_process(11, 1_500, Some(10));
        assert_eq!(resolver.parent_of(&child), Some(parent.as_str()));
        // Unknown parent pid: no link, never guessed.
        let orphan = resolver.resolve_process(12, 1_600, Some(999));
        assert_eq!(resolver.parent_of(&orphan), None);
        // Parent that exited before the child started is not linked.
        assert!(resolver.mark_exited(&parent, 1_700));
        let late = resolver.resolve_process(13, 5_000, Some(10));
        assert_eq!(resolver.parent_of(&late), None);
    }
}
