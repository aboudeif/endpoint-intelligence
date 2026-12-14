import type { GraphEntity, GraphNeighborhood, GraphRelationship } from '../types';

export function entity(partial: Partial<GraphEntity> & { id: string }): GraphEntity {
  return {
    kind: 'process_instance',
    label: partial.id,
    attributes: {},
    status: null,
    attribution: null,
    confidence: null,
    is_group: false,
    member_count: null,
    ...partial,
  };
}

export function rel(
  partial: Partial<GraphRelationship> & { id: string; from: string; to: string },
): GraphRelationship {
  return {
    kind: 'CONTAINS',
    valid_from: null,
    valid_to: null,
    observed_at: null,
    confidence: 1,
    attribution_method: 'observed',
    source_event_id: null,
    ...partial,
  };
}

export function neighborhood(
  center: GraphEntity,
  entities: GraphEntity[],
  relationships: GraphRelationship[],
  extra: Partial<GraphNeighborhood> = {},
): GraphNeighborhood {
  return {
    center,
    entities,
    relationships,
    counts: {
      total_neighbors: entities.length,
      returned_neighbors: entities.length,
      omitted_neighbors: 0,
    },
    truncated: false,
    generated_at: 1735689660000,
    depth: 1,
    at_ms: null,
    limit: 100,
    ...extra,
  };
}

export const host = entity({
  id: 'host:DESKTOP-1',
  kind: 'host',
  label: 'DESKTOP-1',
  attributes: {
    host_id: 'DESKTOP-1',
    process_count: 2500,
    running_process_count: 2400,
    connection_count: 300,
    service_count: 120,
  },
});

export const processesGroup = entity({
  id: 'group:processes',
  kind: 'group',
  label: 'Processes',
  is_group: true,
  member_count: 2500,
  attributes: { group_kind: 'processes', member_kind: 'process_instance', running_count: 2400 },
});

export const chrome = entity({
  id: 'proc-8640-1735689600000',
  kind: 'process_instance',
  label: 'chrome.exe',
  status: 'running',
  attributes: {
    pid: 8640,
    status: 'running',
    cpu_percent: 12,
    memory_bytes: 1503238553,
    disk_read_bps: 12582912,
    disk_write_bps: 3145728,
    net_rx_bps: 15309209,
    net_tx_bps: 4089446,
    thread_count: 42,
    started_at: 1735689600000,
    exited_at: null,
  },
});

export const parent = entity({
  id: 'proc-1000-1735689000000',
  kind: 'process_instance',
  label: 'explorer.exe',
  status: 'running',
  attributes: { pid: 1000, status: 'running', cpu_percent: 1, memory_bytes: 100000000 },
});

export const rootGraph = neighborhood(
  host,
  [
    processesGroup,
    entity({
      id: 'group:network',
      kind: 'group',
      label: 'Network',
      is_group: true,
      member_count: 300,
      attributes: { group_kind: 'network', unattributed_count: 5 },
    }),
    entity({
      id: 'group:files',
      kind: 'group',
      label: 'Files',
      is_group: true,
      member_count: 40,
      attributes: { group_kind: 'files', unattributed_count: 40 },
    }),
    entity({
      id: 'group:services',
      kind: 'group',
      label: 'Services',
      is_group: true,
      member_count: 120,
      attributes: { group_kind: 'services', availability: 'available' },
    }),
    entity({
      id: 'resource:host:host:DESKTOP-1',
      kind: 'resource',
      label: 'Resources',
      attributes: {
        scope: 'host_aggregate_of_observed_processes',
        total_cpu_percent: 55,
        total_memory_bytes: 8000000000,
        total_disk_read_bps: 1000,
        total_disk_write_bps: 2000,
        total_net_rx_bps: 3000,
        total_net_tx_bps: 4000,
      },
    }),
  ],
  [
    rel({ id: 'r1', from: host.id, to: 'group:processes', attribution_method: 'derived_grouping' }),
    rel({ id: 'r2', from: host.id, to: 'group:network', attribution_method: 'derived_grouping' }),
    rel({ id: 'r3', from: host.id, to: 'group:files', attribution_method: 'derived_grouping' }),
    rel({ id: 'r4', from: host.id, to: 'group:services', attribution_method: 'derived_grouping' }),
    rel({
      id: 'r5',
      from: host.id,
      to: 'resource:host:host:DESKTOP-1',
      kind: 'CONSUMES_RESOURCE',
      confidence: 0.5,
      attribution_method: 'correlation',
    }),
  ],
);

export const chromeGraph = neighborhood(
  chrome,
  [
    parent,
    entity({
      id: `group:child_processes:${chrome.id}`,
      kind: 'group',
      label: 'Child Processes',
      is_group: true,
      member_count: 4,
      attributes: { group_kind: 'child_processes' },
    }),
    entity({
      id: `group:network:${chrome.id}`,
      kind: 'group',
      label: 'Network',
      is_group: true,
      member_count: 7,
      attributes: { group_kind: 'network', protocols: ['tcp', 'udp'] },
    }),
    entity({
      id: `resource:process_instance:${chrome.id}`,
      kind: 'resource',
      label: 'Resources',
      attributes: {
        scope: 'process',
        cpu_percent: 12,
        memory_bytes: 1503238553,
        disk_read_bps: 12582912,
        disk_write_bps: 3145728,
        net_rx_bps: 15309209,
        net_tx_bps: 4089446,
      },
    }),
  ],
  [
    rel({ id: 'rp', from: parent.id, to: chrome.id, kind: 'PARENT_OF' }),
    rel({ id: 'rc', from: chrome.id, to: `group:child_processes:${chrome.id}`, attribution_method: 'derived_grouping' }),
    rel({ id: 'rn', from: chrome.id, to: `group:network:${chrome.id}`, attribution_method: 'derived_grouping' }),
    rel({ id: 'rr', from: chrome.id, to: `resource:process_instance:${chrome.id}`, kind: 'CONSUMES_RESOURCE' }),
  ],
);
