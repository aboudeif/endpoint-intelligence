import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import App from '../App';
import { chrome, chromeGraph, entity, neighborhood, processesGroup, rel, rootGraph } from './fixtures';

const groupMembers = Array.from({ length: 100 }, (_, i) =>
  entity({
    id: i === 0 ? chrome.id : `proc-${1000 + i}-1735689600000`,
    label: i === 0 ? 'chrome.exe' : `app-${i}.exe`,
    status: 'running',
    attributes: { pid: 1000 + i, status: 'running', cpu_percent: i === 0 ? 99 : 1, memory_bytes: 1000000 },
  }),
);
const groupGraph = neighborhood(
  processesGroup,
  groupMembers,
  groupMembers.map((member) =>
    rel({
      id: `r-${member.id}`,
      from: processesGroup.id,
      to: member.id,
      attribution_method: 'derived_grouping',
    }),
  ),
  {
    truncated: true,
    counts: { total_neighbors: 2500, returned_neighbors: 100, omitted_neighbors: 2400 },
  },
);

vi.mock('../api', () => ({
  control: vi.fn(async () => ({ ok: true })),
  api: {
    status: vi.fn(async () => ({
      ok: true,
      data: {
        host_id: 'DESKTOP-1',
        profile: 'standard',
        control_enabled: false,
        collectors: [],
        event_count: 0,
      },
    })),
    graphNeighborhood: vi.fn(async (centerId: string) => {
      if (centerId === 'device') return { ok: true, data: rootGraph };
      if (centerId === 'group:processes') return { ok: true, data: groupGraph };
      if (centerId === chrome.id) return { ok: true, data: chromeGraph };
      return { ok: false, error: 'query_failed', message: `unknown entity ${centerId}` };
    }),
    timeline: vi.fn(async () => ({ ok: true, data: { events: [], limit_reached: false } })),
    search: vi.fn(async () => ({
      ok: true,
      data: {
        results: [
          { entityId: chrome.id, kind: 'process_instance', label: 'chrome.exe', detail: 'PID 8640' },
        ],
        truncated: false,
      },
    })),
    aiStatus: vi.fn(async () => ({
      ok: true,
      data: { local_endpoint: '', cloud_enabled: false, cloud_endpoint_configured: false },
    })),
    aiAsk: vi.fn(async () => ({ ok: false, error: 'x', message: 'unavailable' })),
    subscribeEvents: vi.fn(async () => ({
      ok: false,
      error: 'service_unavailable',
      message: 'no shell in tests',
    })),
  },
}));

afterEach(cleanup);

describe('App graph-first shell', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('first refresh at 2,500-process scale: shell → device graph, bounded DOM, no tables', async () => {
    const { container } = render(<App />);
    expect(await screen.findByText('DESKTOP-1')).toBeTruthy();
    expect(screen.getByText(/2500 members/)).toBeTruthy();
    expect(container.querySelector('table')).toBeNull();
    expect(screen.queryByText('AI Insights')).toBeNull();
    // Bottom controls per plan §2.2C.
    expect(screen.getByRole('button', { name: 'Fit graph' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Topology' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Activity' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'AI Help' })).toBeTruthy();
    // No Back at root.
    expect(screen.queryByRole('button', { name: /Back/ })).toBeNull();
  });

  it('drills Device → Processes → chrome.exe and Back restores each level', async () => {
    const { container } = render(<App />);
    fireEvent.click(await screen.findByRole('button', { name: /Open Processes/ }));
    // Bounded: 40 members + center, honest hidden count for 2,500 total.
    await waitFor(() =>
      expect(container.querySelectorAll('.graph-node').length).toBe(41),
    );
    expect(screen.getByText(/\+2460 more not shown/)).toBeTruthy();
    expect(screen.getByRole('button', { name: /Back/ })).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /Open chrome\.exe/ }));
    expect(await screen.findByText('explorer.exe')).toBeTruthy();
    expect(screen.getAllByText(/Started by/).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole('button', { name: /Back/ }));
    await waitFor(() =>
      expect(container.querySelectorAll('.graph-node').length).toBe(41),
    );
    fireEvent.click(screen.getByRole('button', { name: /Back/ }));
    expect(await screen.findByText(/2500 members/)).toBeTruthy();
  });

  it('search navigates into the entity graph', async () => {
    render(<App />);
    await screen.findByText('DESKTOP-1');
    fireEvent.change(screen.getByPlaceholderText(/Search processes/), {
      target: { value: 'chrome' },
    });
    const result = await screen.findByRole('option', { name: /chrome\.exe/ });
    fireEvent.click(result);
    expect(await screen.findByText('explorer.exe')).toBeTruthy();
    expect(screen.getByRole('button', { name: /Back/ })).toBeTruthy();
  });

  it('AI Help opens a contextual sheet, not a permanent panel', async () => {
    render(<App />);
    await screen.findByText('DESKTOP-1');
    expect(screen.queryByText('Explain this node')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'AI Help' }));
    expect(await screen.findByText('Explain this node')).toBeTruthy();
    expect(screen.getByText('Ask Local AI')).toBeTruthy();
    // Cloud ask stays disabled without explicit consent.
    expect(
      (screen.getByRole('button', { name: 'Ask Cloud AI' }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });
});
