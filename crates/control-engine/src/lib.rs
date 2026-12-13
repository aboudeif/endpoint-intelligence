//! Control engine (plan §12, §18, §25): the only place that changes system
//! state. Observation is the default; every control action requires
//! `control_enabled` in configuration, an explicit approval (single-use
//! token, short-lived), and writes an audit entry before and after acting.
//! Applied WFP filters are removable by id (rollback); nothing here runs
//! without those gates, and nothing executes on the development machine —
//! non-Windows apply/terminate return `Unavailable` honestly.

use ei_storage_sqlite::EventStore;
use ei_telemetry::CollectorError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// Storage record kind for policies (allowlisted in ei-storage-sqlite).
pub const POLICY_RECORD_KIND: &str = "policies";
/// Approval tokens live 5 minutes: long enough to read the request, short
/// enough that a leaked token is nearly useless (plan §12.2).
pub const APPROVAL_TTL_MS: i64 = 5 * 60 * 1000;
/// Exit code used when terminating a process at the user's request.
pub const TERMINATE_EXIT_CODE: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyAction {
    Allow,
    Block,
}

impl PolicyAction {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "allow" | "permit" => Some(Self::Allow),
            "block" | "deny" => Some(Self::Block),
            _ => None,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Block => "block",
        }
    }
}

/// Approval workflow states (plan §12.2). Legal transitions are enforced by
/// [`PolicyState::can_transition_to`]; there is no path from `Pending`
/// straight to `Applied`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyState {
    Pending,
    Approved,
    Rejected,
    Applied,
    RolledBack,
}

impl PolicyState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Applied => "applied",
            Self::RolledBack => "rolled_back",
        }
    }
    pub fn can_transition_to(&self, next: PolicyState) -> bool {
        use PolicyState::*;
        matches!(
            (self, next),
            (Pending, Approved)
                | (Pending, Rejected)
                | (Approved, Applied)
                | (Approved, Rejected)
                | (Applied, RolledBack)
                // Re-applying after rollback requires a fresh approval cycle.
                | (RolledBack, Pending)
                | (Rejected, Pending)
        )
    }
}

/// A network control policy. At least one matcher (process path, remote
/// address, remote port) must be set — an unscoped block-everything policy
/// is refused at validation, not discovered after applying it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Policy {
    pub id: String,
    pub name: String,
    pub action: PolicyAction,
    pub process_path: Option<String>,
    pub remote_addr: Option<String>,
    pub remote_port: Option<u16>,
    /// "tcp" | "udp" | None (any).
    pub protocol: Option<String>,
    pub enabled: bool,
    pub version: u32,
    pub state: PolicyState,
    /// WFP filter ids created when applied; rollback deletes exactly these.
    pub filter_ids: Vec<u64>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Policy {
    pub fn new(name: impl Into<String>, action: PolicyAction) -> Self {
        let now = ei_telemetry::now_ms();
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            action,
            process_path: None,
            remote_addr: None,
            remote_port: None,
            protocol: None,
            enabled: true,
            version: 1,
            state: PolicyState::Pending,
            filter_ids: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }

    pub fn validate(&self) -> Result<(), ControlError> {
        if self.name.trim().is_empty() {
            return Err(ControlError::Invalid(
                "policy name must not be empty".into(),
            ));
        }
        if self.process_path.is_none() && self.remote_addr.is_none() && self.remote_port.is_none() {
            return Err(ControlError::Invalid(
                "policy needs at least one matcher (process_path, remote_addr, remote_port); unscoped policies are refused".into(),
            ));
        }
        if let Some(addr) = &self.remote_addr {
            if addr.parse::<std::net::IpAddr>().is_err() {
                return Err(ControlError::Invalid(format!(
                    "remote_addr {addr:?} is not an IP address"
                )));
            }
        }
        if let Some(proto) = &self.protocol {
            if !matches!(proto.to_ascii_lowercase().as_str(), "tcp" | "udp") {
                return Err(ControlError::Invalid(format!(
                    "protocol {proto:?} must be tcp or udp"
                )));
            }
        }
        Ok(())
    }

    /// IP protocol number for the WFP condition (IANA: TCP 6, UDP 17).
    pub fn protocol_number(&self) -> Option<u8> {
        match self
            .protocol
            .as_deref()
            .map(|p| p.to_ascii_lowercase())
            .as_deref()
        {
            Some("tcp") => Some(6),
            Some("udp") => Some(17),
            _ => None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ControlError {
    #[error("invalid control request: {0}")]
    Invalid(String),
    #[error("control is disabled by configuration (control_enabled=false)")]
    Disabled,
    #[error("approval required or invalid: {0}")]
    Approval(String),
    #[error("policy not found: {0}")]
    NotFound(String),
    #[error("illegal state transition: {0}")]
    Transition(String),
    #[error("unavailable on this platform: {0}")]
    Unavailable(String),
    #[error("platform control failed: {0}")]
    Failed(String),
    #[error("storage error: {0}")]
    Storage(String),
}

impl From<CollectorError> for ControlError {
    fn from(e: CollectorError) -> Self {
        match e {
            CollectorError::Unavailable(m) => ControlError::Unavailable(m),
            CollectorError::PermissionDenied(m) => ControlError::Approval(m),
            CollectorError::Failed(m) => ControlError::Failed(m),
        }
    }
}

pub type ControlResult<T> = Result<T, ControlError>;

fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// A pending approval. Only the token hash is stored; the token itself is
/// returned once to the requester for the approver to confirm.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub id: String,
    /// "policy_apply" | "terminate_process" | "packet_capture"
    pub kind: String,
    pub subject_id: String,
    pub requested_by: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub token_hash: String,
    pub consumed: bool,
}

impl ApprovalRequest {
    pub fn is_valid_at(&self, token: &str, now_ms: i64) -> bool {
        !self.consumed && now_ms <= self.expires_at && hash_token(token) == self.token_hash
    }
}

pub struct ControlEngine {
    control_enabled: bool,
    approvals: Vec<ApprovalRequest>,
}

impl ControlEngine {
    /// `control_enabled` comes from configuration (default off, plan §18).
    pub fn new(control_enabled: bool) -> Self {
        Self {
            control_enabled,
            approvals: Vec::new(),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.control_enabled
    }

    fn require_enabled(&self) -> ControlResult<()> {
        if self.control_enabled {
            Ok(())
        } else {
            Err(ControlError::Disabled)
        }
    }

    fn audit(store: &EventStore, actor: &str, action: &str, detail: Value) {
        if let Err(e) = store.audit(actor, action, &detail) {
            // Audit failure must be loud: control without audit is a defect.
            tracing::error!(error = %e, action, "failed to write control audit entry");
        }
    }

    fn save_policy(store: &EventStore, policy: &Policy) -> ControlResult<()> {
        let value =
            serde_json::to_value(policy).map_err(|e| ControlError::Storage(e.to_string()))?;
        store
            .put_record(POLICY_RECORD_KIND, &policy.id, &value)
            .map_err(|e| ControlError::Storage(e.to_string()))
    }

    pub fn get_policy(&self, store: &EventStore, id: &str) -> ControlResult<Policy> {
        let value = store
            .get_record(POLICY_RECORD_KIND, id)
            .map_err(|e| ControlError::Storage(e.to_string()))?
            .ok_or_else(|| ControlError::NotFound(id.to_string()))?;
        serde_json::from_value(value).map_err(|e| ControlError::Storage(e.to_string()))
    }

    pub fn list_policies(&self, store: &EventStore) -> ControlResult<Vec<Policy>> {
        let values = store
            .list_records(POLICY_RECORD_KIND)
            .map_err(|e| ControlError::Storage(e.to_string()))?;
        Ok(values
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect())
    }

    /// Create a policy in `Pending`. Creating is not applying: no system
    /// state changes until approval + apply.
    pub fn create_policy(
        &mut self,
        store: &EventStore,
        actor: &str,
        mut policy: Policy,
    ) -> ControlResult<Policy> {
        policy.validate()?;
        policy.state = PolicyState::Pending;
        policy.filter_ids.clear();
        Self::save_policy(store, &policy)?;
        Self::audit(
            store,
            actor,
            "policy.created",
            json!({"policy_id": policy.id, "name": policy.name, "action": policy.action.as_str()}),
        );
        Ok(policy)
    }

    fn transition(
        &mut self,
        store: &EventStore,
        actor: &str,
        id: &str,
        next: PolicyState,
        audit_action: &str,
    ) -> ControlResult<Policy> {
        let mut policy = self.get_policy(store, id)?;
        if !policy.state.can_transition_to(next) {
            return Err(ControlError::Transition(format!(
                "{} -> {} is not allowed",
                policy.state.as_str(),
                next.as_str()
            )));
        }
        policy.state = next;
        policy.updated_at = ei_telemetry::now_ms();
        Self::save_policy(store, &policy)?;
        Self::audit(
            store,
            actor,
            audit_action,
            json!({"policy_id": policy.id, "state": next.as_str()}),
        );
        Ok(policy)
    }

    pub fn approve_policy(
        &mut self,
        store: &EventStore,
        actor: &str,
        id: &str,
    ) -> ControlResult<Policy> {
        self.transition(store, actor, id, PolicyState::Approved, "policy.approved")
    }

    pub fn reject_policy(
        &mut self,
        store: &EventStore,
        actor: &str,
        id: &str,
    ) -> ControlResult<Policy> {
        self.transition(store, actor, id, PolicyState::Rejected, "policy.rejected")
    }

    /// Issue a single-use approval token for a destructive/apply action.
    /// Returns the token once; only its hash is kept.
    pub fn request_approval(
        &mut self,
        store: &EventStore,
        actor: &str,
        kind: &str,
        subject_id: &str,
    ) -> ControlResult<String> {
        self.require_enabled()?;
        let token = uuid::Uuid::new_v4().to_string();
        let now = ei_telemetry::now_ms();
        self.approvals.push(ApprovalRequest {
            id: uuid::Uuid::new_v4().to_string(),
            kind: kind.to_string(),
            subject_id: subject_id.to_string(),
            requested_by: actor.to_string(),
            created_at: now,
            expires_at: now + APPROVAL_TTL_MS,
            token_hash: hash_token(&token),
            consumed: false,
        });
        Self::audit(
            store,
            actor,
            "control.approval_requested",
            json!({"kind": kind, "subject_id": subject_id}),
        );
        Ok(token)
    }

    fn consume_approval(&mut self, kind: &str, subject_id: &str, token: &str) -> ControlResult<()> {
        let now = ei_telemetry::now_ms();
        let found = self
            .approvals
            .iter_mut()
            .find(|a| a.kind == kind && a.subject_id == subject_id && a.is_valid_at(token, now));
        match found {
            Some(approval) => {
                approval.consumed = true;
                Ok(())
            }
            None => Err(ControlError::Approval(format!(
                "no valid approval token for {kind} on {subject_id} (missing, expired, or already used)"
            ))),
        }
    }

    /// Apply an approved policy: creates WFP filters on Windows. On failure
    /// the policy stays `Approved` (not falsely `Applied`) and the audit
    /// log records the failure.
    pub fn apply_policy(
        &mut self,
        store: &EventStore,
        actor: &str,
        id: &str,
        approval_token: &str,
    ) -> ControlResult<Policy> {
        self.require_enabled()?;
        let mut policy = self.get_policy(store, id)?;
        if policy.state != PolicyState::Approved {
            return Err(ControlError::Transition(format!(
                "policy must be approved before applying (state: {})",
                policy.state.as_str()
            )));
        }
        if !policy.enabled {
            return Err(ControlError::Invalid(
                "policy is disabled; enable it before applying".into(),
            ));
        }
        self.consume_approval("policy_apply", id, approval_token)?;
        Self::audit(
            store,
            actor,
            "policy.apply_started",
            json!({"policy_id": id}),
        );
        match platform::apply_policy_filters(&policy) {
            Ok(filter_ids) => {
                policy.filter_ids = filter_ids;
                policy.state = PolicyState::Applied;
                policy.updated_at = ei_telemetry::now_ms();
                Self::save_policy(store, &policy)?;
                Self::audit(
                    store,
                    actor,
                    "policy.applied",
                    json!({"policy_id": id, "filter_ids": policy.filter_ids}),
                );
                Ok(policy)
            }
            Err(e) => {
                Self::audit(
                    store,
                    actor,
                    "policy.apply_failed",
                    json!({"policy_id": id, "error": e.to_string()}),
                );
                Err(e)
            }
        }
    }

    /// Roll back an applied policy: deletes exactly the filters it created.
    pub fn rollback_policy(
        &mut self,
        store: &EventStore,
        actor: &str,
        id: &str,
    ) -> ControlResult<Policy> {
        self.require_enabled()?;
        let mut policy = self.get_policy(store, id)?;
        if policy.state != PolicyState::Applied {
            return Err(ControlError::Transition(format!(
                "only an applied policy can be rolled back (state: {})",
                policy.state.as_str()
            )));
        }
        platform::remove_filters(&policy.filter_ids)?;
        policy.filter_ids.clear();
        policy.state = PolicyState::RolledBack;
        policy.updated_at = ei_telemetry::now_ms();
        Self::save_policy(store, &policy)?;
        Self::audit(store, actor, "policy.rolled_back", json!({"policy_id": id}));
        Ok(policy)
    }

    /// Terminate a process. Requires control enabled + a fresh approval
    /// token for this PID; audited before and after. Never called by
    /// automation/AI paths (plan §11: AI never executes control).
    pub fn terminate_process(
        &mut self,
        store: &EventStore,
        actor: &str,
        pid: u32,
        approval_token: &str,
    ) -> ControlResult<()> {
        self.require_enabled()?;
        if pid == 0 {
            return Err(ControlError::Invalid(
                "refusing to terminate PID 0 (System Idle)".into(),
            ));
        }
        self.consume_approval("terminate_process", &pid.to_string(), approval_token)?;
        Self::audit(
            store,
            actor,
            "process.terminate_started",
            json!({"pid": pid}),
        );
        match platform::terminate_process(pid) {
            Ok(()) => {
                Self::audit(store, actor, "process.terminated", json!({"pid": pid}));
                Ok(())
            }
            Err(e) => {
                Self::audit(
                    store,
                    actor,
                    "process.terminate_failed",
                    json!({"pid": pid, "error": e.to_string()}),
                );
                Err(e)
            }
        }
    }
}

mod platform {
    use super::*;

    #[cfg(windows)]
    pub fn apply_policy_filters(policy: &Policy) -> ControlResult<Vec<u64>> {
        super::windows_impl::apply_policy_filters(policy)
    }
    #[cfg(not(windows))]
    pub fn apply_policy_filters(_policy: &Policy) -> ControlResult<Vec<u64>> {
        Err(ControlError::Unavailable(
            "WFP filter creation requires Windows".into(),
        ))
    }

    #[cfg(windows)]
    pub fn remove_filters(filter_ids: &[u64]) -> ControlResult<()> {
        super::windows_impl::remove_filters(filter_ids)
    }
    #[cfg(not(windows))]
    pub fn remove_filters(_filter_ids: &[u64]) -> ControlResult<()> {
        Err(ControlError::Unavailable(
            "WFP filter removal requires Windows".into(),
        ))
    }

    #[cfg(windows)]
    pub fn terminate_process(pid: u32) -> ControlResult<()> {
        super::windows_impl::terminate_process(pid)
    }
    #[cfg(not(windows))]
    pub fn terminate_process(_pid: u32) -> ControlResult<()> {
        Err(ControlError::Unavailable(
            "process termination control requires Windows".into(),
        ))
    }
}

#[cfg(windows)]
mod windows_impl;

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> EventStore {
        EventStore::open_in_memory().unwrap()
    }

    fn block_policy() -> Policy {
        let mut p = Policy::new("block example", PolicyAction::Block);
        p.remote_addr = Some("203.0.113.10".into());
        p.remote_port = Some(443);
        p.protocol = Some("tcp".into());
        p
    }

    #[test]
    fn state_machine_has_no_shortcuts() {
        use PolicyState::*;
        assert!(Pending.can_transition_to(Approved));
        assert!(Approved.can_transition_to(Applied));
        assert!(Applied.can_transition_to(RolledBack));
        assert!(!Pending.can_transition_to(Applied));
        assert!(!Pending.can_transition_to(RolledBack));
        assert!(!Rejected.can_transition_to(Applied));
        assert!(!Applied.can_transition_to(Approved));
    }

    #[test]
    fn unscoped_policy_refused() {
        let p = Policy::new("block everything", PolicyAction::Block);
        assert!(p.validate().is_err());
        let mut bad = block_policy();
        bad.remote_addr = Some("not-an-ip".into());
        assert!(bad.validate().is_err());
        assert!(block_policy().validate().is_ok());
    }

    #[test]
    fn workflow_create_approve_apply_gates() {
        let store = store();
        let mut engine = ControlEngine::new(true);
        let policy = engine
            .create_policy(&store, "tester", block_policy())
            .unwrap();
        assert_eq!(policy.state, PolicyState::Pending);
        // Apply before approval: refused.
        assert!(engine
            .apply_policy(&store, "tester", &policy.id, "token")
            .is_err());
        engine.approve_policy(&store, "tester", &policy.id).unwrap();
        // Apply without a valid approval token: refused.
        assert!(matches!(
            engine.apply_policy(&store, "tester", &policy.id, "wrong"),
            Err(ControlError::Approval(_))
        ));
        let token = engine
            .request_approval(&store, "tester", "policy_apply", &policy.id)
            .unwrap();
        assert!(!token.is_empty());
        // On this (non-Windows) machine apply must fail honestly and the
        // policy must remain Approved, never falsely Applied.
        #[cfg(not(windows))]
        {
            assert!(matches!(
                engine.apply_policy(&store, "tester", &policy.id, &token),
                Err(ControlError::Unavailable(_))
            ));
            assert_eq!(
                engine.get_policy(&store, &policy.id).unwrap().state,
                PolicyState::Approved
            );
            // Token was consumed even though apply failed: no replay.
            assert!(matches!(
                engine.apply_policy(&store, "tester", &policy.id, &token),
                Err(ControlError::Approval(_))
            ));
        }
        // Audit trail exists for the workflow.
        let audit = store.list_audit(50).unwrap();
        assert!(audit.iter().any(|a| a.action == "policy.created"));
        assert!(audit.iter().any(|a| a.action == "policy.approved"));
    }

    #[test]
    fn disabled_control_refuses_everything() {
        let store = store();
        let mut engine = ControlEngine::new(false);
        assert!(matches!(
            engine.request_approval(&store, "t", "policy_apply", "x"),
            Err(ControlError::Disabled)
        ));
        assert!(matches!(
            engine.terminate_process(&store, "t", 1234, "tok"),
            Err(ControlError::Disabled)
        ));
    }

    #[test]
    fn approval_token_single_use_and_expiry() {
        let now = 1_000_000;
        let req = ApprovalRequest {
            id: "a".into(),
            kind: "policy_apply".into(),
            subject_id: "p".into(),
            requested_by: "t".into(),
            created_at: now,
            expires_at: now + APPROVAL_TTL_MS,
            token_hash: hash_token("secret"),
            consumed: false,
        };
        assert!(req.is_valid_at("secret", now + 1));
        assert!(!req.is_valid_at("wrong", now + 1));
        assert!(!req.is_valid_at("secret", now + APPROVAL_TTL_MS + 1));
    }

    #[test]
    fn reject_then_reapprove_cycle() {
        let store = store();
        let mut engine = ControlEngine::new(true);
        let policy = engine.create_policy(&store, "t", block_policy()).unwrap();
        engine.reject_policy(&store, "t", &policy.id).unwrap();
        // Rejected cannot jump to Approved directly.
        assert!(engine.approve_policy(&store, "t", &policy.id).is_err());
    }
}
