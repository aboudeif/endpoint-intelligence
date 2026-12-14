/**
 * JSON data shapes returned by the service through the Tauri `query` command.
 * These mirror the service contract; fields the service may omit are optional
 * and the UI renders an explicit "not collected" state for them.
 */

export type QueryKind =
  | 'status'
  | 'topology'
  | 'process_details'
  | 'timeline'
  | 'connections'
  | 'files'
  | 'registry'
  | 'services'
  | 'resources'
  | 'detections'
  | 'investigations'
  | 'ai_status'
  | 'policies'
  | 'search'
  | 'ai_ask';

export type QueryResult<T> =
  | { ok: true; data: T }
  | { ok: false; error: string; message: string };

export interface CollectorHealth {
  name: string;
  status: string;
  detail?: string | null;
  last_event_at?: string | null;
}

export interface StatusPayload {
  connected: boolean;
  host_id: string;
  hostname: string;
  profile: string;
  collectors: CollectorHealth[];
  counts?: {
    running: number;
    suspended: number;
    exited: number;
    connections: number;
    events: number;
  };
}

export interface ProcessInstance {
  instance_id: string;
  pid: number;
  parent_instance_id?: string | null;
  parent_pid?: number | null;
  name: string;
  path?: string | null;
  command_line?: string | null;
  user?: string | null;
  session_id?: number | null;
  integrity?: string | null;
  architecture?: string | null;
  image_hash?: string | null;
  signer?: string | null;
  started_at?: string | null;
  exited_at?: string | null;
  cpu_percent: number;
  memory_bytes: number;
  disk_read_bps: number;
  disk_write_bps: number;
  net_rx_bps: number;
  net_tx_bps: number;
  thread_count?: number | null;
  status: string;
}

export interface ConnectionRecord {
  id: string;
  process_instance_id?: string | null;
  pid?: number | null;
  protocol: string;
  local_addr: string;
  local_port: number;
  remote_addr: string;
  remote_port: number;
  state: string;
  bytes_sent: number;
  bytes_received: number;
  first_seen?: string | null;
  last_seen?: string | null;
  attribution?: string | null;
}

export interface PageMetadata {
  total?: number;
  returned: number;
  limit: number;
  truncated: boolean;
  limit_reached?: boolean;
}

export interface TopologyPayload {
  processes: ProcessInstance[];
  connections: ConnectionRecord[];
  entities?: LooseRecord[];
  relationships?: LooseRecord[];
  counts?: {
    processes: number;
    connections: number;
    entities: number;
    relationships: number;
  };
  truncated?: boolean;
  generated_at: number | string;
}

export interface EventEnvelope {
  schema_version: string;
  event_id: string;
  event_type: string;
  occurred_at: string;
  observed_at?: string | null;
  ingested_at?: string | null;
  source_id?: string | null;
  provider?: string | null;
  host_id?: string | null;
  entity_type?: string | null;
  entity_id?: string | null;
  process_instance_id?: string | null;
  correlation_id?: string | null;
  causation_id?: string | null;
  attribution?: string | null;
  confidence?: number | null;
  is_estimated?: boolean;
  payload: Record<string, unknown>;
  raw_evidence_reference?: string | null;
}

export interface TimelinePayload {
  events: EventEnvelope[];
  page?: PageMetadata;
}

export interface ConnectionsPayload {
  connections: ConnectionRecord[];
  page?: PageMetadata;
}

/** Loosely-typed records: the service owns these schemas; UI renders known keys. */
export type LooseRecord = Record<string, unknown>;

export interface FilesPayload {
  activities: LooseRecord[];
  page?: PageMetadata;
}
export interface RegistryPayload {
  changes: LooseRecord[];
  page?: PageMetadata;
}
export interface ServicesPayload {
  services: LooseRecord[];
  page?: PageMetadata;
}

export interface ResourcePoint {
  t: string;
  cpu: number;
  memory: number;
  disk: number;
  network: number;
}
export interface ResourcesPayload {
  series: ResourcePoint[];
}

export interface DetectionsPayload {
  detections: LooseRecord[];
  page?: PageMetadata;
}
export interface InvestigationsPayload {
  investigations: LooseRecord[];
  page?: PageMetadata;
}

export interface AiInsights {
  risk_score: number;
  summary: string;
  findings: string[];
}
export interface AiStatusPayload {
  local: { endpoint: string; available: boolean; model?: string | null };
  cloud: { enabled: boolean; available: boolean };
  insights?: AiInsights | null;
}

export interface PoliciesPayload {
  policies: LooseRecord[];
  page?: PageMetadata;
  control_enabled: boolean;
}

export interface ProcessDetailsPayload {
  process?: ProcessInstance;
  modules?: LooseRecord[] | null;
  threads?: LooseRecord[] | null;
  [key: string]: unknown;
}

export interface SearchPayload {
  results: LooseRecord[];
}

export interface AiAskPayload {
  answer: string;
  model?: string | null;
}

export interface ControlResult {
  ok: boolean;
  message?: string;
  [key: string]: unknown;
}
