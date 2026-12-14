/**
 * Defensive normalization for service payloads. TypeScript types describe
 * the contract, but a malformed/null field from a real machine must never
 * throw during render and blank the whole interface (alpha.5 lesson).
 * Numeric epoch-ms timestamps are the backend contract (alpha.6).
 */
import { GRAPH_QUERY_LIMIT, SEARCH_RESULT_LIMIT } from './constants';
import type {
  AiStatusPayload,
  EventEnvelope,
  GraphEntity,
  GraphNeighborhood,
  GraphRelationship,
  SearchPayload,
  StatusPayload,
  TimelinePayload,
} from './types';

function asRecord(value: unknown): Record<string, unknown> {
  return value && typeof value === 'object' ? (value as Record<string, unknown>) : {};
}

function optionalString(value: unknown): string | null {
  return typeof value === 'string' && value.length > 0 ? value : null;
}

function optionalNumber(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

function epochMs(value: unknown): number | null {
  const numeric = optionalNumber(value);
  if (numeric != null) return numeric;
  if (typeof value === 'string' && value.length > 0) {
    const parsed = Date.parse(value);
    return Number.isNaN(parsed) ? null : parsed;
  }
  return null;
}

export function normalizeEntity(input: unknown): GraphEntity | null {
  const raw = asRecord(input);
  const id = optionalString(raw.id);
  if (!id) return null;
  return {
    id,
    kind: optionalString(raw.kind) ?? 'event',
    label: optionalString(raw.label) ?? id,
    attributes: asRecord(raw.attributes),
    status: optionalString(raw.status),
    attribution: optionalString(raw.attribution),
    confidence: optionalNumber(raw.confidence),
    is_group: raw.is_group === true,
    member_count: optionalNumber(raw.member_count),
  };
}

export function normalizeRelationship(input: unknown): GraphRelationship | null {
  const raw = asRecord(input);
  const id = optionalString(raw.id);
  const from = optionalString(raw.from);
  const to = optionalString(raw.to);
  if (!id || !from || !to) return null;
  return {
    id,
    from,
    to,
    kind: optionalString(raw.kind) ?? 'CORRELATED_WITH',
    valid_from: epochMs(raw.valid_from),
    valid_to: epochMs(raw.valid_to),
    observed_at: epochMs(raw.observed_at),
    confidence: optionalNumber(raw.confidence),
    attribution_method: optionalString(raw.attribution_method),
    source_event_id: optionalString(raw.source_event_id),
  };
}

/**
 * Validates a graph_neighborhood payload. Returns null when the center
 * is missing/malformed so the caller shows an error state instead of
 * an empty-but-successful graph. Entities are deduplicated and bounded
 * to the query limit even if the service misbehaves.
 */
export function normalizeGraphNeighborhood(input: unknown): GraphNeighborhood | null {
  const raw = asRecord(input);
  const center = normalizeEntity(raw.center);
  if (!center) return null;
  const seen = new Set<string>([center.id]);
  const entities: GraphEntity[] = [];
  if (Array.isArray(raw.entities)) {
    for (const item of raw.entities) {
      const entity = normalizeEntity(item);
      if (!entity || seen.has(entity.id)) continue;
      seen.add(entity.id);
      entities.push(entity);
      if (entities.length >= GRAPH_QUERY_LIMIT) break;
    }
  }
  const relationships: GraphRelationship[] = [];
  const relSeen = new Set<string>();
  if (Array.isArray(raw.relationships)) {
    for (const item of raw.relationships) {
      const rel = normalizeRelationship(item);
      if (!rel || relSeen.has(rel.id)) continue;
      if (!seen.has(rel.from) || !seen.has(rel.to)) continue;
      relSeen.add(rel.id);
      relationships.push(rel);
    }
  }
  const counts: Record<string, number> = {};
  for (const [key, value] of Object.entries(asRecord(raw.counts))) {
    const numeric = optionalNumber(value);
    if (numeric != null) counts[key] = numeric;
  }
  return {
    center,
    entities,
    relationships,
    counts,
    truncated: raw.truncated === true,
    generated_at: epochMs(raw.generated_at) ?? 0,
    depth: optionalNumber(raw.depth) ?? 1,
    at_ms: epochMs(raw.at_ms),
    limit: optionalNumber(raw.limit) ?? GRAPH_QUERY_LIMIT,
  };
}

export function normalizeEvent(input: unknown): EventEnvelope | null {
  const raw = asRecord(input);
  const eventId = optionalString(raw.event_id);
  const eventType = optionalString(raw.event_type);
  const occurred = epochMs(raw.occurred_at_ms ?? raw.occurred_at);
  if (!eventId || !eventType || occurred == null) return null;
  return {
    event_id: eventId,
    event_type: eventType,
    occurred_at_ms: occurred,
    entity_type: optionalString(raw.entity_type),
    entity_id: optionalString(raw.entity_id),
    process_instance_id: optionalString(raw.process_instance_id),
    attribution: optionalString(raw.attribution),
    confidence: optionalNumber(raw.confidence),
    is_estimated: raw.is_estimated === true,
    payload: asRecord(raw.payload),
  };
}

export function normalizeEvents(input: unknown): EventEnvelope[] {
  if (!Array.isArray(input)) return [];
  const events: EventEnvelope[] = [];
  for (const item of input) {
    const event = normalizeEvent(item);
    if (event) events.push(event);
  }
  return events;
}

export function normalizeTimelinePayload(input: unknown): TimelinePayload {
  const raw = asRecord(input);
  const page = asRecord(raw.page);
  return {
    events: normalizeEvents(raw.events),
    limit_reached: page.limit_reached === true || page.truncated === true,
  };
}

export function normalizeStatusPayload(input: unknown): StatusPayload {
  const raw = asRecord(input);
  const collectors = Array.isArray(raw.collectors)
    ? raw.collectors.map((item) => {
        const collector = asRecord(item);
        return {
          name:
            optionalString(collector.name) ??
            optionalString(collector.collector_id) ??
            'collector',
          status: optionalString(collector.status) ?? 'unknown',
          detail: optionalString(collector.detail) ?? optionalString(collector.message),
        };
      })
    : [];
  return {
    host_id: optionalString(raw.host_id) ?? '',
    profile: optionalString(raw.profile) ?? 'standard',
    control_enabled: raw.control_enabled === true,
    collectors,
    event_count: optionalNumber(raw.event_count),
  };
}

export function normalizeAiStatusPayload(input: unknown): AiStatusPayload {
  const raw = asRecord(input);
  const local = asRecord(raw.local);
  const cloud = asRecord(raw.cloud);
  return {
    local_endpoint: optionalString(raw.local_endpoint) ?? optionalString(local.endpoint) ?? '',
    cloud_enabled: raw.cloud_enabled === true || cloud.enabled === true,
    cloud_endpoint_configured:
      raw.cloud_endpoint_configured === true || cloud.available === true,
  };
}

/**
 * Backend search returns processes + events. Results navigate into the
 * graph: a process centers its instance graph; an event centers its
 * entity/process graph when attribution exists.
 */
export function normalizeSearchPayload(input: unknown): SearchPayload {
  const raw = asRecord(input);
  const results: SearchPayload['results'] = [];
  if (Array.isArray(raw.processes)) {
    for (const item of raw.processes) {
      const proc = asRecord(item);
      const id = optionalString(proc.instance_id);
      if (!id) continue;
      const pid = optionalNumber(proc.pid);
      results.push({
        entityId: id,
        kind: 'process_instance',
        label: optionalString(proc.name) ?? id,
        detail: pid != null ? `PID ${pid}` : '',
      });
    }
  }
  if (Array.isArray(raw.events)) {
    for (const item of normalizeEvents(raw.events)) {
      const target = item.process_instance_id ?? item.entity_id;
      if (!target) continue;
      results.push({
        entityId: target,
        kind: 'event',
        label: item.event_type,
        detail: item.event_id,
      });
    }
  }
  const processesPage = asRecord(raw.processes_page);
  const eventsPage = asRecord(raw.events_page);
  return {
    results: results.slice(0, SEARCH_RESULT_LIMIT),
    truncated:
      processesPage.truncated === true ||
      eventsPage.truncated === true ||
      results.length > SEARCH_RESULT_LIMIT,
  };
}
