import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import {
  MAX_TOPOLOGY_DEPTH,
  MAX_TOPOLOGY_LEAVES,
  MAX_TOPOLOGY_NODES,
} from '../constants';
import { Topology } from '../components/Topology';
import { ErrorBoundary } from '../components/ErrorBoundary';
import { translate } from '../i18n';
import { layoutTopology } from '../layout';
import { sanitizeConnections, sanitizeProcesses } from '../normalize';
import type { ProcessInstance } from '../types';

const LARGE_PROCESS_COUNT = 2500;
const MAX_CANVAS_WIDTH_PX = 12_000;
const RENDER_BUDGET_MS = 5_000;

function processes(count: number): ProcessInstance[] {
  return Array.from({ length: count }, (_, i) => ({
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

describe('large real-machine topology', () => {
  it('bounds rendered nodes, leaves, depth, and canvas size at 2,500 processes', () => {
    const data = processes(LARGE_PROCESS_COUNT);
    const layout = layoutTopology(data, new Set(), {
      maxVisibleNodes: MAX_TOPOLOGY_NODES,
      maxLeafNodes: MAX_TOPOLOGY_LEAVES,
      maxDepth: MAX_TOPOLOGY_DEPTH,
      focusId: 'p-2499',
    });
    expect(layout.totalCount).toBe(LARGE_PROCESS_COUNT);
    expect(layout.visibleIds.length).toBeLessThanOrEqual(MAX_TOPOLOGY_NODES);
    expect(layout.renderedLeafCount).toBeLessThanOrEqual(MAX_TOPOLOGY_LEAVES);
    expect(layout.hiddenCount).toBe(LARGE_PROCESS_COUNT - layout.visibleIds.length);
    expect(layout.visibleIds).toContain('p-2499');
    expect(layout.width).toBeLessThan(MAX_CANVAS_WIDTH_PX);
    expect(Math.max(...[...layout.positions.values()].map((p) => p.depth))).toBeLessThanOrEqual(
      MAX_TOPOLOGY_DEPTH,
    );
  });

  it('renders the actual Topology component without an unbounded DOM/canvas', () => {
    const start = performance.now();
    const { container } = render(
      <Topology
        processes={processes(LARGE_PROCESS_COUNT)}
        selectedId="p-2499"
        onSelect={() => undefined}
        collapsed={new Set()}
        onToggleCollapse={() => undefined}
        zoom={1}
        history={new Map()}
        historyVersion={0}
        filters={{ processes: true, network: true, files: true, services: true, resources: true }}
        side={{
          networkCount: LARGE_PROCESS_COUNT,
          networkRxBps: 0,
          networkTxBps: 0,
          fileCount: 0,
          registryCount: 0,
          serviceCount: 0,
          cpuPercent: 1,
          memoryLabel: '1 GB',
          diskBps: 0,
        }}
        cpuHistory={[]}
        memoryHistory={[]}
        diskHistory={[]}
        t={(key) => translate('en', key)}
      />,
    );
    const elapsed = performance.now() - start;
    const cards = container.querySelectorAll('.node-card');
    const inner = container.querySelector('.canvas-inner') as HTMLElement;
    expect(cards.length).toBeGreaterThan(0);
    expect(cards.length).toBeLessThanOrEqual(MAX_TOPOLOGY_NODES);
    expect(container.querySelectorAll('*').length).toBeLessThan(5_000);
    expect(Number.parseFloat(inner.style.width)).toBeLessThan(MAX_CANVAS_WIDTH_PX);
    expect(container.textContent).toContain(String(LARGE_PROCESS_COUNT));
    expect(elapsed).toBeLessThan(RENDER_BUDGET_MS);
  });

  it('handles a 2,500-deep parent chain iteratively', () => {
    const chain = processes(LARGE_PROCESS_COUNT).map((proc, i) => ({
      ...proc,
      parent_instance_id: i === 0 ? null : `p-${i - 1}`,
    }));
    const layout = layoutTopology(chain, new Set(), {
      maxVisibleNodes: MAX_TOPOLOGY_NODES,
      maxLeafNodes: MAX_TOPOLOGY_LEAVES,
      maxDepth: MAX_TOPOLOGY_DEPTH,
      focusId: 'p-2499',
    });
    expect(layout.visibleIds).toContain('p-2499');
    expect(layout.visibleIds.length).toBeLessThanOrEqual(MAX_TOPOLOGY_NODES);
    expect(layout.height).toBeLessThanOrEqual(
      (MAX_TOPOLOGY_DEPTH + 1) * 92 + MAX_TOPOLOGY_DEPTH * 64,
    );
  });
});

describe('payload normalization and error boundary', () => {
  it('drops duplicates and coerces malformed process/connection fields', () => {
    const sanitized = sanitizeProcesses([
      { instance_id: 'a', pid: 'bad', name: null, status: null, cpu_percent: Number.NaN },
      { instance_id: 'a', pid: 2, name: 'duplicate.exe', status: 'running' },
      null,
      { pid: 3 },
    ]);
    expect(sanitized).toHaveLength(1);
    expect(sanitized[0].name).toBe('a');
    expect(sanitized[0].status).toBe('unknown');
    expect(sanitized[0].cpu_percent).toBe(0);

    const connections = sanitizeConnections([
      { id: 'c1', protocol: null, local_addr: null, local_port: 'bad' },
      { id: 'c1', protocol: 'tcp' },
    ]);
    expect(connections).toHaveLength(1);
    expect(connections[0].protocol).toBe('unknown');
    expect(connections[0].local_port).toBe(0);
  });

  it('shows a localized error state instead of a blank screen', () => {
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    function Boom(): never {
      throw new Error('synthetic render failure');
    }
    render(
      <ErrorBoundary onReset={() => undefined}>
        <Boom />
      </ErrorBoundary>,
    );
    expect(screen.getByRole('alert').textContent).toContain('Interface error');
    expect(screen.getByRole('alert').textContent).toContain('synthetic render failure');
    consoleError.mockRestore();
  });
});
