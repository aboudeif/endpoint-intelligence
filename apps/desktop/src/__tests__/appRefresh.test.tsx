import { render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import App from '../App';
import { MAX_TOPOLOGY_NODES } from '../constants';
import type { ProcessInstance } from '../types';

const LARGE_PROCESS_COUNT = 2500;

function processes(): ProcessInstance[] {
  return Array.from({ length: LARGE_PROCESS_COUNT }, (_, i) => ({
    instance_id: `p-${i}`,
    pid: 1000 + i,
    parent_instance_id: i === 0 ? null : `p-${Math.floor((i - 1) / 4)}`,
    name: `process-${i}.exe`,
    cpu_percent: i % 100,
    memory_bytes: 1024 * (i + 1),
    disk_read_bps: 0,
    disk_write_bps: 0,
    net_rx_bps: 0,
    net_tx_bps: 0,
    status: 'running',
  }));
}

const ok = <T,>(data: T) => Promise.resolve({ ok: true as const, data });

vi.mock('../api', () => ({
  api: {
    status: () =>
      ok({
        host_id: 'host-1',
        profile: 'standard',
        control_enabled: false,
        collectors: [{ collector_id: 'process.etw', status: 'available' }],
        event_count: 0,
      }),
    topology: () =>
      ok({
        processes: processes(),
        connections: [],
        counts: {
          processes: LARGE_PROCESS_COUNT,
          connections: LARGE_PROCESS_COUNT,
          entities: LARGE_PROCESS_COUNT,
          relationships: LARGE_PROCESS_COUNT - 1,
        },
        truncated: false,
        generated_at: Date.now(),
      }),
    timeline: () =>
      ok({
        events: [
          {
            event_id: 'evt-1',
            event_type: 'process.started',
            occurred_at: Date.now(),
            observed_at: Date.now(),
            ingested_at: Date.now(),
            entity_id: 'proc-1',
            payload: {},
          },
        ],
      }),
    connections: () => ok({ connections: [] }),
    files: () => ok({ records: [{ path: 'C:\\temp\\a.txt' }], events: [] }),
    registry: () => ok({ records: [{ key: 'HKCU\\Software\\Example' }] }),
    services: () => ok({ services: [] }),
    resources: () =>
      ok({
        process_count: LARGE_PROCESS_COUNT,
        total_cpu_percent: 42,
        total_memory_bytes: 1024 * 1024,
        system: { host_id: 'host-1' },
        top_processes: processes().slice(0, 50),
      }),
    detections: () => ok({ detections: [] }),
    investigations: () => ok({ investigations: [] }),
    aiStatus: () =>
      ok({
        local_endpoint: 'http://127.0.0.1:11434',
        cloud_enabled: false,
        cloud_endpoint_configured: false,
      }),
    policies: () => ok({ policies: [], control_enabled: false }),
    processDetails: () => ok({}),
    search: () => ok({ results: [] }),
    aiAsk: () => ok({ answer: '' }),
  },
  control: () => Promise.resolve({ ok: true }),
}));

describe('first refresh with real-scale data', () => {
  it('renders shell, then bounded topology data, without white-screen crash', async () => {
    const { container } = render(<App />);

    // Shell is present before the first refresh resolves.
    expect(screen.getByText('Endpoint Intelligence')).toBeTruthy();

    await waitFor(() => {
      expect(container.querySelectorAll('.node-card').length).toBeGreaterThan(0);
    });

    expect(container.querySelectorAll('.node-card').length).toBeLessThanOrEqual(
      MAX_TOPOLOGY_NODES,
    );
    expect(container.textContent).toContain(String(LARGE_PROCESS_COUNT));
    expect(container.textContent).not.toContain('Interface error');
    expect(container.querySelector('.error-boundary')).toBeNull();
  });
});
