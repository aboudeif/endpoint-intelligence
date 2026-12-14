import { describe, expect, it } from 'vitest';
import {
  emptyTimelineStore,
  eventTargetEntityId,
  ingestEvents,
} from '../timeline';
import type { EventEnvelope } from '../types';

function event(id: string, ms: number, extra: Partial<EventEnvelope> = {}): EventEnvelope {
  return {
    event_id: id,
    event_type: 'process.started',
    occurred_at_ms: ms,
    entity_type: null,
    entity_id: null,
    process_instance_id: null,
    attribution: null,
    confidence: null,
    is_estimated: false,
    payload: {},
    ...extra,
  };
}

describe('timeline store (subscribe replay)', () => {
  it('deduplicates replay overlap and advances the cursor', () => {
    let store = ingestEvents(emptyTimelineStore(), [event('e1', 100), event('e2', 200)]);
    expect(store.cursor).toBe('e2');
    // Reconnect replay overlaps e2, then adds e3.
    store = ingestEvents(store, [event('e2', 200), event('e3', 300)]);
    expect(store.events.map((e) => e.event_id)).toEqual(['e1', 'e2', 'e3']);
    expect(store.cursor).toBe('e3');
    // Pure duplicate batch is a no-op (same reference).
    expect(ingestEvents(store, [event('e3', 300)])).toBe(store);
  });

  it('surfaces telemetry gaps and page limits instead of hiding them', () => {
    const store = ingestEvents(
      emptyTimelineStore(),
      [event('e1', 100), event('gap-1', 150, { event_type: 'telemetry.gap' })],
      { limitReached: true },
    );
    expect(store.hasGap).toBe(true);
    expect(store.limitReached).toBe(true);
  });

  it('bounds the store and marks trimming as a gap (backpressure)', () => {
    const batch = Array.from({ length: 10 }, (_, i) => event(`e${i}`, i * 100));
    const store = ingestEvents(emptyTimelineStore(), batch, { maxEvents: 4 });
    expect(store.events).toHaveLength(4);
    expect(store.events.at(0)?.event_id).toBe('e6');
    expect(store.hasGap).toBe(true);
  });

  it('event focus targets the attributed entity graph', () => {
    expect(eventTargetEntityId(event('e1', 1, { process_instance_id: 'proc-1' }))).toBe('proc-1');
    expect(eventTargetEntityId(event('e2', 1, { entity_id: 'file:x' }))).toBe('file:x');
    expect(eventTargetEntityId(event('e3', 1))).toBeNull();
  });
});
