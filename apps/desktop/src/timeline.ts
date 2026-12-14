/**
 * Time-rail event store (Task I): cursor replay with deduplication,
 * telemetry-gap detection and bounded backpressure. Pure and tested;
 * the App feeds it timeline pages and subscribe batches.
 */
import { MAX_TIMELINE_EVENTS } from './constants';
import type { EventEnvelope } from './types';

export const GAP_EVENT_TYPE = 'telemetry.gap';

export interface TimelineStore {
  /** Events sorted oldest → newest, deduplicated by event_id. */
  events: EventEnvelope[];
  /** Last event id accepted (subscribe replay cursor). */
  cursor: string;
  /** True when stored history has a known hole (gap event or trimming). */
  hasGap: boolean;
  /** True when the initial page hit its limit (older events exist). */
  limitReached: boolean;
}

export function emptyTimelineStore(): TimelineStore {
  return { events: [], cursor: '', hasGap: false, limitReached: false };
}

function isGap(event: EventEnvelope): boolean {
  return event.event_type === GAP_EVENT_TYPE;
}

/**
 * Merge a batch (initial page or subscribe replay) into the store.
 * Duplicates by event_id are dropped; the store stays bounded and
 * trimming is surfaced as a gap, never silent.
 */
export function ingestEvents(
  store: TimelineStore,
  batch: EventEnvelope[],
  options: { limitReached?: boolean; maxEvents?: number } = {},
): TimelineStore {
  const maxEvents = options.maxEvents ?? MAX_TIMELINE_EVENTS;
  const seen = new Set(store.events.map((event) => event.event_id));
  const fresh = batch.filter((event) => !seen.has(event.event_id));
  if (fresh.length === 0 && !options.limitReached) return store;
  const merged = [...store.events, ...fresh].sort(
    (a, b) => a.occurred_at_ms - b.occurred_at_ms || a.event_id.localeCompare(b.event_id),
  );
  const trimmed = merged.length > maxEvents;
  const events = trimmed ? merged.slice(merged.length - maxEvents) : merged;
  return {
    events,
    cursor: events.at(-1)?.event_id ?? store.cursor,
    hasGap: store.hasGap || trimmed || fresh.some(isGap),
    limitReached: store.limitReached || options.limitReached === true,
  };
}

/** Graph entity an event navigates to, when attribution supports it. */
export function eventTargetEntityId(event: EventEnvelope): string | null {
  return event.process_instance_id ?? event.entity_id ?? null;
}

export function eventSummary(event: EventEnvelope): string {
  const payload = event.payload ?? {};
  for (const key of ['summary', 'details', 'message', 'path', 'remote', 'query', 'name']) {
    const value = payload[key];
    if (typeof value === 'string' && value) return value;
  }
  return '';
}

/** Events related to the focused entity (for AI context / highlighting). */
export function eventsForEntity(events: EventEnvelope[], entityId: string): EventEnvelope[] {
  return events.filter(
    (event) => event.process_instance_id === entityId || event.entity_id === entityId,
  );
}

/** Marker position 0..1 of an event inside the store's time range. */
export function markerFraction(store: TimelineStore, occurredAtMs: number): number {
  const first = store.events.at(0)?.occurred_at_ms;
  const last = store.events.at(-1)?.occurred_at_ms;
  if (first == null || last == null || last <= first) return 0;
  return Math.min(1, Math.max(0, (occurredAtMs - first) / (last - first)));
}
