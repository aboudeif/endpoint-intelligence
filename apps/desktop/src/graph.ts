/**
 * Graph navigation state machine, deterministic hub-and-spoke layout,
 * and typed node/edge presentation (graph-first plan §3, §5–§7).
 * Pure functions; React components only render what these return.
 */
import { MAX_VISIBLE_NODES, SHORT_PATH_SEGMENTS } from './constants';
import { formatBytes, formatEpochMs, formatPercent, formatRate, shortPath } from './format';
import { translate, type MessageKey } from './i18n';
import { LAYOUT } from './theme';
import type { Language } from './constants';
import type {
  GraphEntity,
  GraphFilters,
  GraphNeighborhood,
  GraphRelationship,
} from './types';

// ---------------------------------------------------------------------------
// Navigation state machine (Task D)
// ---------------------------------------------------------------------------

export interface GraphNavigationState {
  entityId: string;
  entityKind: string;
  entityLabel: string;
  graph: GraphNeighborhood;
  zoom: number;
  pan: { x: number; y: number };
  selectedRelationshipId: string | null;
  filters: GraphFilters;
  /** Historical cursor (epoch ms); null = live. */
  timestamp: number | null;
  /** How many neighbors are revealed (bounded rendering). */
  visibleLimit: number;
  /** Highlighted entity (e.g. from a timeline event), if any. */
  highlightedEntityId: string | null;
}

export interface NavigationStack {
  /** Previous levels, root first. Current level is separate. */
  history: GraphNavigationState[];
  current: GraphNavigationState;
}

export function emptyFilters(): GraphFilters {
  return { relationshipKinds: [], entityKinds: [] };
}

export function makeNavState(
  graph: GraphNeighborhood,
  overrides: Partial<GraphNavigationState> = {},
): GraphNavigationState {
  return {
    entityId: graph.center.id,
    entityKind: graph.center.kind,
    entityLabel: graph.center.label,
    graph,
    zoom: LAYOUT.zoomDefault,
    pan: { x: 0, y: 0 },
    selectedRelationshipId: null,
    filters: emptyFilters(),
    timestamp: graph.at_ms,
    visibleLimit: MAX_VISIBLE_NODES,
    highlightedEntityId: null,
    ...overrides,
  };
}

export function createStack(root: GraphNavigationState): NavigationStack {
  return { history: [], current: root };
}

/** Push current level and enter the target entity/group graph. */
export function navigateTo(stack: NavigationStack, next: GraphNavigationState): NavigationStack {
  return { history: [...stack.history, stack.current], current: next };
}

export const navigateToEntity = navigateTo;
export const navigateToGroup = navigateTo;

/** Pop one level, restoring its stored state exactly (no refetch). */
export function goBack(stack: NavigationStack): NavigationStack {
  const previous = stack.history.at(-1);
  if (!previous) return stack;
  return { history: stack.history.slice(0, -1), current: previous };
}

/** Truncate to a breadcrumb level (0 = root) and restore it exactly. */
export function goToBreadcrumb(stack: NavigationStack, index: number): NavigationStack {
  const levels = [...stack.history, stack.current];
  if (index < 0 || index >= levels.length) return stack;
  return { history: levels.slice(0, index), current: levels[index] };
}

export function resetToRoot(stack: NavigationStack): NavigationStack {
  return goToBreadcrumb(stack, 0);
}

/** Re-apply a stored state as current (Back/breadcrumb/session restore). */
export function restoreGraphState(
  stack: NavigationStack,
  state: GraphNavigationState,
): NavigationStack {
  return { history: stack.history, current: state };
}

export function breadcrumbOf(stack: NavigationStack): GraphNavigationState[] {
  return [...stack.history, stack.current];
}

export function isRoot(stack: NavigationStack): boolean {
  return stack.history.length === 0;
}

/** Update fields of the current level in place (camera, filters, cursor). */
export function updateCurrent(
  stack: NavigationStack,
  patch: Partial<GraphNavigationState>,
): NavigationStack {
  return { history: stack.history, current: { ...stack.current, ...patch } };
}

// ---------------------------------------------------------------------------
// Deterministic hub-and-spoke layout (Task E)
// ---------------------------------------------------------------------------

export type Sector =
  | 'parent'
  | 'children'
  | 'network'
  | 'files'
  | 'services'
  | 'resources'
  | 'members'
  | 'other';

export interface PlacedNode {
  entity: GraphEntity;
  x: number;
  y: number;
  sector: Sector;
}

/** Sector anchor angles (radians, 0 = east, counter-clockwise positive y down). */
const SECTOR_ANGLES: Record<Sector, number> = {
  parent: -Math.PI / 2,
  children: Math.PI / 2,
  network: 0,
  files: Math.PI,
  services: -Math.PI / 4,
  resources: Math.PI / 4,
  members: Math.PI / 2,
  other: (3 * Math.PI) / 4,
};

const SECTOR_ORDER: Sector[] = [
  'parent',
  'services',
  'network',
  'resources',
  'children',
  'members',
  'files',
  'other',
];

function groupKind(entity: GraphEntity): string | null {
  const value = entity.attributes.group_kind;
  return typeof value === 'string' ? value : null;
}

export function sectorFor(
  center: GraphEntity,
  entity: GraphEntity,
  relationships: GraphRelationship[],
): Sector {
  const rel = relationships.find(
    (r) =>
      (r.from === center.id && r.to === entity.id) ||
      (r.from === entity.id && r.to === center.id),
  );
  if (rel?.kind === 'PARENT_OF') {
    return rel.to === center.id ? 'parent' : 'children';
  }
  if (center.is_group) return 'members';
  const gk = groupKind(entity);
  if (gk === 'child_processes' || gk === 'processes') return 'children';
  if (gk === 'network') return 'network';
  if (gk === 'files') return 'files';
  if (gk === 'services') return 'services';
  switch (entity.kind) {
    case 'connection':
    case 'network_endpoint':
    case 'network_flow':
    case 'socket':
      return 'network';
    case 'file':
      return 'files';
    case 'service':
    case 'driver':
      return 'services';
    case 'resource':
      return 'resources';
    case 'process_instance':
      return 'children';
    default:
      return 'other';
  }
}

/** Rendering priority: groups and the parent stay visible first. */
function priority(entity: GraphEntity, sector: Sector): number {
  if (sector === 'parent') return 0;
  if (entity.is_group) return 1;
  if (entity.kind === 'resource') return 2;
  return 3;
}

export interface LayoutResult {
  placed: PlacedNode[];
  /** Entities returned by the backend but not rendered (bounded). */
  hiddenCount: number;
}

/**
 * Stable radial layout: same neighborhood always yields the same
 * placement (sorted by sector, priority, label, id). Crowded sectors
 * spill onto outer rings instead of overlapping.
 */
export function layoutNeighborhood(
  graph: GraphNeighborhood,
  visibleLimit: number,
): LayoutResult {
  const annotated = graph.entities.map((entity) => ({
    entity,
    sector: sectorFor(graph.center, entity, graph.relationships),
  }));
  const sorted = [...annotated].sort((a, b) => {
    const byPriority = priority(a.entity, a.sector) - priority(b.entity, b.sector);
    if (byPriority !== 0) return byPriority;
    const bySector = SECTOR_ORDER.indexOf(a.sector) - SECTOR_ORDER.indexOf(b.sector);
    if (bySector !== 0) return bySector;
    // Most active members first so bounded rendering keeps the
    // relevant nodes visible (deterministic tie-breaks follow).
    const cpuA = num(a.entity, 'cpu_percent') ?? 0;
    const cpuB = num(b.entity, 'cpu_percent') ?? 0;
    if (cpuA !== cpuB) return cpuB - cpuA;
    const byLabel = a.entity.label.localeCompare(b.entity.label);
    if (byLabel !== 0) return byLabel;
    return a.entity.id.localeCompare(b.entity.id);
  });
  const visible = sorted.slice(0, Math.max(0, visibleLimit));
  const hiddenCount = sorted.length - visible.length;

  const bySector = new Map<Sector, typeof visible>();
  for (const item of visible) {
    const list = bySector.get(item.sector) ?? [];
    list.push(item);
    bySector.set(item.sector, list);
  }

  const placed: PlacedNode[] = [];
  for (const sector of SECTOR_ORDER) {
    const items = bySector.get(sector);
    if (!items?.length) continue;
    const anchor = SECTOR_ANGLES[sector];
    // Members of an opened group spread around the full circle.
    const fullCircle = sector === 'members';
    items.forEach((item, index) => {
      let angle: number;
      let radius: number;
      if (fullCircle) {
        const perRing = Math.max(1, Math.floor((2 * Math.PI) / LAYOUT.minAngleStep));
        const ring = Math.floor(index / perRing);
        const inRing = index % perRing;
        const ringCount = Math.min(perRing, items.length - ring * perRing);
        angle = -Math.PI / 2 + (inRing / Math.max(1, ringCount)) * 2 * Math.PI;
        radius = LAYOUT.ringRadius + ring * LAYOUT.ringGap;
      } else {
        // Fan out around the sector anchor; outer rings when crowded.
        const maxFan = Math.PI / 2.4;
        const perRing = Math.max(1, Math.floor(maxFan / LAYOUT.minAngleStep) + 1);
        const ring = Math.floor(index / perRing);
        const inRing = index % perRing;
        const ringCount = Math.min(perRing, items.length - ring * perRing);
        const offset =
          ringCount <= 1 ? 0 : (inRing / (ringCount - 1) - 0.5) * Math.min(maxFan, (ringCount - 1) * LAYOUT.minAngleStep);
        angle = anchor + offset;
        radius = LAYOUT.ringRadius + ring * LAYOUT.ringGap;
      }
      placed.push({
        entity: item.entity,
        x: Math.cos(angle) * radius,
        y: Math.sin(angle) * radius,
        sector,
      });
    });
  }
  return { placed, hiddenCount };
}

/** Zoom that fits placed nodes (plus center) into a viewport. */
export function fitZoom(placed: PlacedNode[], width: number, height: number): number {
  if (width <= 0 || height <= 0) return LAYOUT.zoomDefault;
  let extentX = LAYOUT.centerWidth / 2;
  let extentY = LAYOUT.centerHeight / 2;
  for (const node of placed) {
    extentX = Math.max(extentX, Math.abs(node.x) + LAYOUT.nodeWidth / 2);
    extentY = Math.max(extentY, Math.abs(node.y) + LAYOUT.nodeHeight / 2);
  }
  const zoom = Math.min(
    (width - LAYOUT.fitPadding) / (extentX * 2),
    (height - LAYOUT.fitPadding) / (extentY * 2),
  );
  return Math.min(LAYOUT.zoomMax, Math.max(LAYOUT.zoomMin, zoom));
}

export function clampZoom(zoom: number): number {
  return Math.min(LAYOUT.zoomMax, Math.max(LAYOUT.zoomMin, zoom));
}

// ---------------------------------------------------------------------------
// Typed node / edge presentation (Tasks F–H)
// ---------------------------------------------------------------------------

export interface NodeLine {
  label: string;
  value: string;
  /** Endpoint/path values always render LTR. */
  ltr?: boolean;
}

function num(entity: GraphEntity, key: string): number | null {
  const value = entity.attributes[key];
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

function str(entity: GraphEntity, key: string): string | null {
  const value = entity.attributes[key];
  return typeof value === 'string' && value.length > 0 ? value : null;
}

function strList(entity: GraphEntity, key: string): string[] {
  const value = entity.attributes[key];
  return Array.isArray(value)
    ? value.filter((item): item is string => typeof item === 'string')
    : [];
}

export function kindLabelKey(kind: string): MessageKey {
  switch (kind) {
    case 'host':
      return 'kindHost';
    case 'process_instance':
      return 'kindProcess';
    case 'connection':
      return 'kindConnection';
    case 'network_endpoint':
      return 'kindEndpoint';
    case 'file':
      return 'kindFile';
    case 'service':
      return 'kindService';
    case 'driver':
      return 'kindDriver';
    case 'resource':
      return 'kindResource';
    case 'group':
      return 'kindGroup';
    case 'event':
      return 'kindEvent';
    default:
      return 'kindGeneric';
  }
}

export function groupLabelKey(entity: GraphEntity): MessageKey {
  switch (groupKind(entity)) {
    case 'processes':
      return 'groupProcesses';
    case 'child_processes':
      return 'groupChildProcesses';
    case 'network':
      return 'groupNetwork';
    case 'files':
      return 'groupFiles';
    case 'services':
      return 'groupServices';
    default:
      return 'groupGeneric';
  }
}

/** Display label: groups/resources localize; real names stay as collected. */
export function entityDisplayLabel(entity: GraphEntity, lang: Language): string {
  if (entity.is_group) return translate(lang, groupLabelKey(entity));
  if (entity.kind === 'resource') return translate(lang, 'kindResource');
  if (entity.kind === 'host') return entity.label || translate(lang, 'device');
  return entity.label;
}

function statusText(entity: GraphEntity, lang: Language): string {
  const status = entity.status ?? str(entity, 'status') ?? str(entity, 'state');
  if (!status) return translate(lang, 'statusUnknown');
  if (status === 'running') return translate(lang, 'statusRunning');
  if (status === 'exited') return translate(lang, 'statusExited');
  return status;
}

function attributionText(entity: GraphEntity, lang: Language): string {
  const attribution = entity.attribution ?? str(entity, 'attribution');
  if (attribution === 'exact') return translate(lang, 'attributionExact');
  if (attribution === 'inferred') return translate(lang, 'attributionInferred');
  return translate(lang, 'attributionUnknown');
}

/** Direct-information lines for a node card, per plan §5. */
export function nodeLines(entity: GraphEntity, lang: Language): NodeLine[] {
  const t = (key: MessageKey) => translate(lang, key);
  const lines: NodeLine[] = [];
  const push = (label: string, value: string, ltr = false) => lines.push({ label, value, ltr });

  if (entity.is_group) {
    const count = entity.member_count ?? num(entity, 'member_count');
    if (count != null) push(t('members'), String(count));
    const running = num(entity, 'running_count');
    if (running != null) push(t('runningCount'), String(running));
    const protocols = strList(entity, 'protocols');
    if (protocols.length) push(t('protocols'), protocols.join(', ').toUpperCase(), true);
    const unattributed = num(entity, 'unattributed_count');
    if (unattributed != null && unattributed > 0) {
      push(t('unattributedCount'), String(unattributed));
    }
    const availability = str(entity, 'availability');
    if (availability === 'unavailable') {
      push(t('status'), str(entity, 'status_detail') ?? t('unavailable'));
    }
    return lines;
  }

  switch (entity.kind) {
    case 'host': {
      const processes = num(entity, 'process_count');
      const running = num(entity, 'running_process_count');
      const connections = num(entity, 'connection_count');
      const services = num(entity, 'service_count');
      if (processes != null) push(t('processesCount'), String(processes));
      if (running != null) push(t('runningCount'), String(running));
      if (connections != null) push(t('connectionsCount'), String(connections));
      if (services != null) push(t('servicesCount'), String(services));
      return lines;
    }
    case 'process_instance': {
      const pid = num(entity, 'pid');
      if (pid != null) push(t('pid'), String(pid), true);
      push(t('status'), statusText(entity, lang));
      push(t('cpu'), formatPercent(num(entity, 'cpu_percent')));
      push(t('memory'), formatBytes(num(entity, 'memory_bytes')));
      const diskR = num(entity, 'disk_read_bps');
      const diskW = num(entity, 'disk_write_bps');
      if (diskR != null || diskW != null) {
        push(t('disk'), `${t('diskRead')} ${formatRate(diskR)} · ${t('diskWrite')} ${formatRate(diskW)}`, true);
      }
      const netRx = num(entity, 'net_rx_bps');
      const netTx = num(entity, 'net_tx_bps');
      if (netRx != null || netTx != null) {
        push(t('network'), `↓ ${formatRate(netRx)} · ↑ ${formatRate(netTx)}`, true);
      }
      const threads = num(entity, 'thread_count');
      if (threads != null) push(t('threads'), String(threads));
      return lines;
    }
    case 'connection': {
      const protocol = str(entity, 'protocol');
      if (protocol) push(t('protocols'), protocol.toUpperCase(), true);
      const localAddr = str(entity, 'local_addr');
      const localPort = num(entity, 'local_port');
      if (localAddr) push(t('localEndpoint'), `${localAddr}:${localPort ?? '—'}`, true);
      const remoteAddr = str(entity, 'remote_addr');
      const remotePort = num(entity, 'remote_port');
      if (remoteAddr) push(t('remoteEndpoint'), `${remoteAddr}:${remotePort ?? '—'}`, true);
      push(t('connectionState'), statusText(entity, lang));
      const sent = num(entity, 'bytes_sent');
      const received = num(entity, 'bytes_received');
      if (sent != null) push(t('bytesSent'), formatBytes(sent));
      if (received != null) push(t('bytesReceived'), formatBytes(received));
      push(t('attribution'), attributionText(entity, lang));
      return lines;
    }
    case 'network_endpoint': {
      const hostname = str(entity, 'hostname');
      // Domain only when DNS was observed; otherwise the IP stands alone.
      push(t('dnsName'), hostname ?? t('dnsNotObserved'), Boolean(hostname));
      const address = str(entity, 'address');
      if (address) push(t('address'), address, true);
      const port = num(entity, 'port');
      if (port != null) push(t('port'), String(port), true);
      const protocols = strList(entity, 'protocols');
      if (protocols.length) push(t('protocols'), protocols.join(', ').toUpperCase(), true);
      const count = num(entity, 'connection_count');
      if (count != null) push(t('connectionsCount'), String(count));
      return lines;
    }
    case 'file': {
      const path = str(entity, 'path');
      if (path) push(t('path'), shortPath(path, SHORT_PATH_SEGMENTS), true);
      const size = num(entity, 'size_bytes');
      push(t('size'), size != null ? formatBytes(size) : t('unknown'));
      const action = str(entity, 'action');
      if (action) push(t('lastOperation'), action);
      const last = num(entity, 'last_observed_at_ms');
      if (last != null) push(t('lastObserved'), formatEpochMs(last));
      const owner = str(entity, 'associated_process_instance_id');
      push(
        t('associatedProcess'),
        owner ?? t('attributionUnknown'),
        Boolean(owner),
      );
      return lines;
    }
    case 'service':
    case 'driver': {
      push(t('status'), statusText(entity, lang));
      const pid = num(entity, 'pid');
      if (pid != null) push(t('pid'), String(pid), true);
      const startType = str(entity, 'start_type');
      if (startType) push(t('startType'), startType);
      const deps = strList(entity, 'dependencies');
      if (deps.length) push(t('dependencies'), deps.join(', '), true);
      push(t('attribution'), attributionText(entity, lang));
      return lines;
    }
    case 'resource': {
      const scope = str(entity, 'scope');
      push(
        t('scopeLabel'),
        scope === 'process' ? t('scopeProcess') : t('scopeHostAggregate'),
      );
      push(t('cpu'), formatPercent(num(entity, 'cpu_percent') ?? num(entity, 'total_cpu_percent')));
      push(t('memory'), formatBytes(num(entity, 'memory_bytes') ?? num(entity, 'total_memory_bytes')));
      const diskR = num(entity, 'disk_read_bps') ?? num(entity, 'total_disk_read_bps');
      const diskW = num(entity, 'disk_write_bps') ?? num(entity, 'total_disk_write_bps');
      push(t('disk'), `${t('diskRead')} ${formatRate(diskR)} · ${t('diskWrite')} ${formatRate(diskW)}`, true);
      const netRx = num(entity, 'net_rx_bps') ?? num(entity, 'total_net_rx_bps');
      const netTx = num(entity, 'net_tx_bps') ?? num(entity, 'total_net_tx_bps');
      push(t('network'), `↓ ${formatRate(netRx)} · ↑ ${formatRate(netTx)}`, true);
      return lines;
    }
    default: {
      if (entity.status) push(t('status'), statusText(entity, lang));
      push(t('attribution'), attributionText(entity, lang));
      return lines;
    }
  }
}

export type EdgeStyle = 'observed' | 'inferred' | 'derived';

/** Inferred/derived edges are distinguishable by line style, not color alone. */
export function edgeStyle(rel: GraphRelationship): EdgeStyle {
  if (rel.kind === 'CONTAINS' || rel.attribution_method === 'derived_grouping') {
    return 'derived';
  }
  if (
    rel.attribution_method === 'pid_match' ||
    rel.attribution_method === 'pid_time_overlap' ||
    rel.attribution_method === 'correlation' ||
    (rel.confidence != null && rel.confidence < 1)
  ) {
    return 'inferred';
  }
  return 'observed';
}

/** Human-readable edge label from the center's point of view. */
export function relationshipLabel(
  rel: GraphRelationship,
  centerId: string,
  lang: Language,
): string {
  const t = (key: MessageKey) => translate(lang, key);
  switch (rel.kind) {
    case 'PARENT_OF':
      return rel.to === centerId ? t('relParentOf') : t('relParentOfForward');
    case 'CONTAINS':
      return t('relContains');
    case 'CONNECTS_TO':
      return t('relConnectsTo');
    case 'HOSTS_SERVICE':
      return t('relHostsService');
    case 'USES_SERVICE':
      return t('relUsesService');
    case 'DEPENDS_ON':
      return t('relDependsOn');
    case 'WRITES_FILE':
      return t('relWritesFile');
    case 'READS_FILE':
      return t('relReadsFile');
    case 'CORRELATED_WITH':
      return t('relCorrelatedWith');
    case 'CONSUMES_RESOURCE':
      return t('relConsumesResource');
    default:
      return t('relGeneric');
  }
}

/** Simple recognizable glyph per kind (no emoji-as-icon dependency). */
export function kindGlyph(entity: GraphEntity): string {
  if (entity.is_group) {
    switch (groupKind(entity)) {
      case 'processes':
      case 'child_processes':
        return '▦';
      case 'network':
        return '⇄';
      case 'files':
        return '▤';
      case 'services':
        return '⚙';
      default:
        return '▦';
    }
  }
  switch (entity.kind) {
    case 'host':
      return '⌂';
    case 'connection':
      return '⇄';
    case 'network_endpoint':
      return '◎';
    case 'file':
      return '▤';
    case 'service':
    case 'driver':
      return '⚙';
    case 'resource':
      return '◔';
    default:
      return '●';
  }
}
