/**
 * Typed graph contracts mirroring the backend `graph_neighborhood`
 * payload (contracts/json-schema/query-payloads.md). Field names are
 * snake_case exactly as the service serializes them. No loose records
 * for core graph data; unknown values stay null and render as unknown.
 */

export type GraphEntityKind =
  | 'host'
  | 'process_instance'
  | 'executable'
  | 'thread'
  | 'module'
  | 'handle'
  | 'memory_region'
  | 'file'
  | 'registry_key'
  | 'service'
  | 'driver'
  | 'device'
  | 'network_interface'
  | 'socket'
  | 'connection'
  | 'network_flow'
  | 'dns_observation'
  | 'network_endpoint'
  | 'packet_observation'
  | 'resource'
  | 'event'
  | 'group'
  | 'detection'
  | 'investigation'
  | 'policy'
  | 'evidence'
  | 'collector';

export type GraphRelationshipKind =
  | 'PARENT_OF'
  | 'CREATED_BY'
  | 'CHILD_OF'
  | 'RUNS_AS'
  | 'CONNECTS_TO'
  | 'READS_FILE'
  | 'WRITES_FILE'
  | 'MODIFIES_REGISTRY'
  | 'LOADS_MODULE'
  | 'OWNS_HANDLE'
  | 'BINDS_SOCKET'
  | 'LISTENS_ON'
  | 'SENDS_TO'
  | 'RECEIVES_FROM'
  | 'USES_SERVICE'
  | 'HOSTS_SERVICE'
  | 'DEPENDS_ON'
  | 'CONSUMES_RESOURCE'
  | 'OBSERVED_IN'
  | 'CORRELATED_WITH'
  | 'CONTAINS';

export interface GraphEntity {
  id: string;
  kind: GraphEntityKind | string;
  label: string;
  attributes: Record<string, unknown>;
  status: string | null;
  attribution: string | null;
  confidence: number | null;
  is_group: boolean;
  member_count: number | null;
}

export interface GraphRelationship {
  id: string;
  from: string;
  to: string;
  kind: GraphRelationshipKind | string;
  valid_from: number | null;
  valid_to: number | null;
  observed_at: number | null;
  confidence: number | null;
  attribution_method: string | null;
  source_event_id: string | null;
}

export interface GraphNeighborhood {
  center: GraphEntity;
  entities: GraphEntity[];
  relationships: GraphRelationship[];
  counts: Record<string, number>;
  truncated: boolean;
  generated_at: number;
  depth: number;
  at_ms: number | null;
  limit: number;
}

export interface GraphNeighborhoodRequest {
  center_entity_id: string;
  depth: number;
  relationship_kinds: string[];
  entity_kinds: string[];
  at_ms: number | null;
  limit: number;
}

export interface GraphFilters {
  relationshipKinds: string[];
  entityKinds: string[];
}

export type QueryKind =
  | 'status'
  | 'graph_neighborhood'
  | 'timeline'
  | 'ai_status'
  | 'search'
  | 'ai_ask';

export type QueryResult<T> =
  | { ok: true; data: T }
  | { ok: false; error: string; message: string };

export interface CollectorHealth {
  name: string;
  status: string;
  detail: string | null;
}

export interface StatusPayload {
  host_id: string;
  profile: string;
  control_enabled: boolean;
  collectors: CollectorHealth[];
  event_count: number | null;
}

export interface EventEnvelope {
  event_id: string;
  event_type: string;
  /** Epoch milliseconds (backend contract). */
  occurred_at_ms: number;
  entity_type: string | null;
  entity_id: string | null;
  process_instance_id: string | null;
  attribution: string | null;
  confidence: number | null;
  is_estimated: boolean;
  payload: Record<string, unknown>;
}

export interface TimelinePayload {
  events: EventEnvelope[];
  limit_reached: boolean;
}

export interface SubscribeBatch {
  events: EventEnvelope[];
  /** Cursor to pass on the next subscribe call (last event id seen). */
  cursor: string;
  /** True when the replay batch filled the bound; call again promptly. */
  more: boolean;
}

export interface SearchResultItem {
  entityId: string;
  kind: string;
  label: string;
  detail: string;
}

export interface SearchPayload {
  results: SearchResultItem[];
  truncated: boolean;
}

export interface AiStatusPayload {
  local_endpoint: string;
  cloud_enabled: boolean;
  cloud_endpoint_configured: boolean;
}

export interface AiAskPayload {
  answer: string;
  model?: string | null;
  [key: string]: unknown;
}

export interface ControlResult {
  ok: boolean;
  message?: string;
  error?: string;
  [key: string]: unknown;
}
