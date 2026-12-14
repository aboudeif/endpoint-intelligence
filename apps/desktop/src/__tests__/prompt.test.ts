import { describe, expect, it } from 'vitest';
import { buildAiContext } from '../prompt';
import { chrome, chromeGraph } from './fixtures';
import type { EventEnvelope } from '../types';

const events: EventEnvelope[] = [
  {
    event_id: 'evt-1',
    event_type: 'network.connection',
    occurred_at_ms: 1735689660000,
    entity_type: 'process_instance',
    entity_id: chrome.id,
    process_instance_id: chrome.id,
    attribution: 'exact',
    confidence: 1,
    is_estimated: false,
    payload: { remote: '93.184.216.34:443' },
  },
  {
    event_id: 'evt-other',
    event_type: 'process.started',
    occurred_at_ms: 1735689660000,
    entity_type: null,
    entity_id: 'proc-other',
    process_instance_id: 'proc-other',
    attribution: null,
    confidence: null,
    is_estimated: false,
    payload: {},
  },
];

describe('AI graph context', () => {
  it('includes focus, neighbors, relationships and only related events', () => {
    const context = buildAiContext('en', chromeGraph, null, events, 'explain_node');
    expect(context.prompt).toContain('chrome.exe');
    expect(context.prompt).toContain('explorer.exe');
    expect(context.prompt).toContain('PARENT_OF');
    expect(context.prompt).toContain('[evt-1]');
    expect(context.prompt).not.toContain('evt-other');
    expect(context.prompt).toContain('Explain this entity');
  });

  it('separates derived/inferred relationships from observations', () => {
    const context = buildAiContext('en', chromeGraph, null, events, 'analyze_behavior');
    // CONTAINS grouping edges are inferences, PARENT_OF is observed.
    expect(context.inferences.some((line) => line.includes('CONTAINS'))).toBe(true);
    expect(context.observations.some((line) => line.includes('PARENT_OF'))).toBe(true);
    expect(context.prompt).toContain('## Inferences');
    expect(context.prompt).toContain('## Limitations');
  });

  it('marks the selected relationship and states truncation limits', () => {
    const selected = chromeGraph.relationships[0];
    const truncated = {
      ...chromeGraph,
      truncated: true,
      counts: { total_neighbors: 2500, returned_neighbors: 4, omitted_neighbors: 2496 },
    };
    const context = buildAiContext('en', truncated, selected, [], 'explain_relationship');
    expect(context.prompt).toContain('[SELECTED]');
    expect(context.limitations.some((line) => line.includes('2496'))).toBe(true);
    expect(context.limitations.some((line) => line.includes('No events'))).toBe(true);
  });
});
