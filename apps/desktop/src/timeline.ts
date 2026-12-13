/** Timeline dock categorization (pure, unit-tested via layout suite imports). */
import type { EventEnvelope } from './types';

export type TimelineTab = 'timeline' | 'events' | 'connections' | 'files' | 'dns' | 'packets';

export const TIMELINE_TABS: TimelineTab[] = [
  'timeline',
  'events',
  'connections',
  'files',
  'dns',
  'packets',
];

const TAB_PATTERNS: Record<Exclude<TimelineTab, 'timeline' | 'events'>, RegExp> = {
  connections: /network|connection|tcp|udp|connect/i,
  files: /file/i,
  dns: /dns/i,
  packets: /packet/i,
};

export function filterEvents(events: EventEnvelope[], tab: TimelineTab): EventEnvelope[] {
  if (tab === 'timeline' || tab === 'events') return events;
  const pattern = TAB_PATTERNS[tab];
  return events.filter((e) => pattern.test(e.event_type));
}

export function eventSummary(event: EventEnvelope): string {
  const payload = event.payload ?? {};
  for (const key of ['summary', 'details', 'message', 'path', 'remote', 'query', 'name']) {
    const value = payload[key];
    if (typeof value === 'string' && value) return value;
  }
  const entries = Object.entries(payload).slice(0, 3);
  return entries.map(([k, v]) => `${k}=${String(v)}`).join(' ');
}
