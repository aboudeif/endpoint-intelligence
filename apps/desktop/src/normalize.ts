/**
 * Defensive normalization for service payloads. TypeScript types describe
 * the contract, but a malformed/null field from a real machine must never
 * throw during render and blank the whole interface.
 */
import type { ConnectionRecord, ProcessInstance } from './types';

function finiteNumber(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : 0;
}

function optionalString(value: unknown): string | null {
  return typeof value === 'string' && value.length > 0 ? value : null;
}

function optionalNumber(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

export function sanitizeProcesses(input: unknown): ProcessInstance[] {
  if (!Array.isArray(input)) return [];
  const seen = new Set<string>();
  const processes: ProcessInstance[] = [];
  for (const raw of input) {
    if (!raw || typeof raw !== 'object') continue;
    const record = raw as Record<string, unknown>;
    const instanceId =
      typeof record.instance_id === 'string' && record.instance_id.length > 0
        ? record.instance_id
        : null;
    if (!instanceId || seen.has(instanceId)) continue;
    seen.add(instanceId);
    processes.push({
      instance_id: instanceId,
      pid: finiteNumber(record.pid),
      parent_instance_id: optionalString(record.parent_instance_id),
      parent_pid: optionalNumber(record.parent_pid),
      name: optionalString(record.name) ?? instanceId,
      path: optionalString(record.path),
      command_line: optionalString(record.command_line),
      user: optionalString(record.user),
      session_id: optionalNumber(record.session_id),
      integrity: optionalString(record.integrity),
      architecture: optionalString(record.architecture),
      image_hash: optionalString(record.image_hash),
      signer: optionalString(record.signer),
      started_at: timestampString(record.started_at),
      exited_at: optionalString(record.exited_at),
      cpu_percent: finiteNumber(record.cpu_percent),
      memory_bytes: finiteNumber(record.memory_bytes),
      disk_read_bps: finiteNumber(record.disk_read_bps),
      disk_write_bps: finiteNumber(record.disk_write_bps),
      net_rx_bps: finiteNumber(record.net_rx_bps),
      net_tx_bps: finiteNumber(record.net_tx_bps),
      thread_count: optionalNumber(record.thread_count),
      status: optionalString(record.status) ?? 'unknown',
    });
  }
  return processes;
}

export function sanitizeConnections(input: unknown): ConnectionRecord[] {
  if (!Array.isArray(input)) return [];
  const seen = new Set<string>();
  const connections: ConnectionRecord[] = [];
  for (const raw of input) {
    if (!raw || typeof raw !== 'object') continue;
    const record = raw as Record<string, unknown>;
    const id =
      typeof record.id === 'string' && record.id.length > 0 ? record.id : null;
    if (!id || seen.has(id)) continue;
    seen.add(id);
    connections.push({
      id,
      process_instance_id: optionalString(record.process_instance_id),
      pid: optionalNumber(record.pid),
      protocol: optionalString(record.protocol) ?? 'unknown',
      local_addr: optionalString(record.local_addr) ?? '—',
      local_port: finiteNumber(record.local_port),
      remote_addr: optionalString(record.remote_addr) ?? '—',
      remote_port: finiteNumber(record.remote_port),
      state: optionalString(record.state) ?? 'unknown',
      bytes_sent: finiteNumber(record.bytes_sent),
      bytes_received: finiteNumber(record.bytes_received),
      first_seen: optionalString(record.first_seen),
      last_seen: optionalString(record.last_seen),
      attribution: optionalString(record.attribution),
    });
  }
  return connections;
}

import type {
  AiStatusPayload,
  DetectionsPayload,
  EventEnvelope,
  FilesPayload,
  InvestigationsPayload,
  LooseRecord,
  PageMetadata,
  PoliciesPayload,
  RegistryPayload,
  ResourcesPayload,
  ServicesPayload,
  StatusPayload,
  TimelinePayload,
} from './types';

function asRecord(value: unknown): Record<string, unknown> {
  return value && typeof value === 'object' ? (value as Record<string, unknown>) : {};
}

function looseRecords(value: unknown): LooseRecord[] {
  return Array.isArray(value)
    ? value.filter(
        (item): item is LooseRecord => Boolean(item) && typeof item === 'object',
      )
    : [];
}

function timestampString(value: unknown): string | null {
  if (typeof value === 'string' && value.length > 0) return value;
  if (typeof value === 'number' && Number.isFinite(value)) {
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? null : date.toISOString();
  }
  return null;
}

function pageMetadata(value: unknown): PageMetadata | undefined {
  const page = asRecord(value);
  if (typeof page.returned !== 'number' || typeof page.limit !== 'number') return undefined;
  return {
    total: optionalNumber(page.total) ?? undefined,
    returned: page.returned,
    limit: page.limit,
    truncated: page.truncated === true,
    limit_reached: page.limit_reached === true,
  };
}

/**
 * Service/frontend contract adapters. The service payloads are the wire
 * contract; these functions translate their actual field names into the
 * UI shapes and guarantee every array/object the render path dereferences.
 * Alpha.4 crashed white on first refresh because files/registry used
 * `records` (UI expected activities/changes), resources had no `series`,
 * and AI status was flat (UI expected local/cloud objects).
 */
export function normalizeStatusPayload(input: unknown): StatusPayload {
  const raw = asRecord(input);
  const counts = asRecord(raw.counts);
  const hasCounts = ['running', 'suspended', 'exited', 'connections', 'events'].some(
    (key) => typeof counts[key] === 'number',
  );
  return {
    connected: raw.connected !== false,
    host_id: optionalString(raw.host_id) ?? '',
    hostname: optionalString(raw.hostname) ?? optionalString(raw.host_id) ?? '',
    profile: optionalString(raw.profile) ?? 'standard',
    collectors: looseRecords(raw.collectors).map((collector) => ({
      name: optionalString(collector.name) ?? optionalString(collector.collector_id) ?? 'collector',
      status: optionalString(collector.status) ?? 'unknown',
      detail: optionalString(collector.detail),
      last_event_at: optionalString(collector.last_event_at),
    })),
    counts: hasCounts
      ? {
          running: finiteNumber(counts.running),
          suspended: finiteNumber(counts.suspended),
          exited: finiteNumber(counts.exited),
          connections: finiteNumber(counts.connections),
          events: finiteNumber(counts.events),
        }
      : undefined,
  };
}

export function normalizeFilesPayload(input: unknown): FilesPayload {
  const raw = asRecord(input);
  return {
    activities: looseRecords(raw.activities ?? raw.records ?? raw.events),
    page: pageMetadata(raw.page),
  };
}

export function normalizeRegistryPayload(input: unknown): RegistryPayload {
  const raw = asRecord(input);
  return {
    changes: looseRecords(raw.changes ?? raw.records),
    page: pageMetadata(raw.page),
  };
}

export function normalizeServicesPayload(input: unknown): ServicesPayload {
  const raw = asRecord(input);
  return { services: looseRecords(raw.services), page: pageMetadata(raw.page) };
}

export function normalizeDetectionsPayload(input: unknown): DetectionsPayload {
  const raw = asRecord(input);
  return { detections: looseRecords(raw.detections), page: pageMetadata(raw.page) };
}

export function normalizeInvestigationsPayload(input: unknown): InvestigationsPayload {
  const raw = asRecord(input);
  return {
    investigations: looseRecords(raw.investigations),
    page: pageMetadata(raw.page),
  };
}

export function normalizePoliciesPayload(input: unknown): PoliciesPayload {
  const raw = asRecord(input);
  return {
    policies: looseRecords(raw.policies),
    page: pageMetadata(raw.page),
    control_enabled: raw.control_enabled === true,
  };
}

export function normalizeResourcesPayload(input: unknown): ResourcesPayload {
  const raw = asRecord(input);
  if (Array.isArray(raw.series)) {
    return {
      series: raw.series
        .filter((point): point is Record<string, unknown> =>
          Boolean(point) && typeof point === 'object',
        )
        .map((point) => ({
          t: optionalString(point.t) ?? new Date().toISOString(),
          cpu: finiteNumber(point.cpu),
          memory: finiteNumber(point.memory),
          disk: finiteNumber(point.disk),
          network: finiteNumber(point.network),
        })),
    };
  }
  const topProcesses = sanitizeProcesses(raw.top_processes);
  return {
    series: [
      {
        t: new Date().toISOString(),
        cpu: finiteNumber(raw.total_cpu_percent),
        memory: finiteNumber(raw.total_memory_bytes),
        disk: topProcesses.reduce(
          (sum, proc) => sum + proc.disk_read_bps + proc.disk_write_bps,
          0,
        ),
        network: topProcesses.reduce(
          (sum, proc) => sum + proc.net_rx_bps + proc.net_tx_bps,
          0,
        ),
      },
    ],
  };
}

export function normalizeAiStatusPayload(input: unknown): AiStatusPayload {
  const raw = asRecord(input);
  const local = asRecord(raw.local);
  const cloud = asRecord(raw.cloud);
  const insights = asRecord(raw.insights);
  const localEndpoint = optionalString(local.endpoint) ?? optionalString(raw.local_endpoint) ?? '';
  const cloudEnabled = cloud.enabled === true || raw.cloud_enabled === true;
  return {
    local: {
      endpoint: localEndpoint,
      available: local.available === true,
      model: optionalString(local.model),
    },
    cloud: {
      enabled: cloudEnabled,
      available:
        cloud.available === true ||
        (cloudEnabled && raw.cloud_endpoint_configured === true),
    },
    insights:
      Object.keys(insights).length === 0
        ? null
        : {
            risk_score: finiteNumber(insights.risk_score),
            summary: optionalString(insights.summary) ?? '',
            findings: Array.isArray(insights.findings)
              ? insights.findings.filter(
                  (finding): finding is string => typeof finding === 'string',
                )
              : [],
          },
  };
}

export function normalizeTimelinePayload(input: unknown): TimelinePayload {
  const raw = asRecord(input);
  const events: EventEnvelope[] = [];
  if (Array.isArray(raw.events)) {
    for (const item of raw.events) {
      const event = asRecord(item);
      const eventId = optionalString(event.event_id);
      const eventType = optionalString(event.event_type);
      const occurredAt = timestampString(event.occurred_at);
      if (!eventId || !eventType || !occurredAt) continue;
      events.push({
        schema_version: optionalString(event.schema_version) ?? '',
        event_id: eventId,
        event_type: eventType,
        occurred_at: occurredAt,
        observed_at: timestampString(event.observed_at),
        ingested_at: timestampString(event.ingested_at),
        source_id: optionalString(event.source_id),
        provider: optionalString(event.provider),
        host_id: optionalString(event.host_id),
        entity_type: optionalString(event.entity_type),
        entity_id: optionalString(event.entity_id),
        process_instance_id: optionalString(event.process_instance_id),
        correlation_id: optionalString(event.correlation_id),
        causation_id: optionalString(event.causation_id),
        attribution: optionalString(event.attribution),
        confidence: optionalNumber(event.confidence),
        is_estimated: event.is_estimated === true,
        payload: asRecord(event.payload),
        raw_evidence_reference: optionalString(event.raw_evidence_reference),
      });
    }
  }
  return { events, page: pageMetadata(raw.page) };
}
