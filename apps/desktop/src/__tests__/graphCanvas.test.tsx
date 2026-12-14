import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { GraphCanvas, type GraphCanvasProps } from '../components/GraphCanvas';
import { chrome, chromeGraph, entity, neighborhood, rel, rootGraph } from './fixtures';

function props(overrides: Partial<GraphCanvasProps> = {}): GraphCanvasProps {
  return {
    lang: 'en',
    graph: rootGraph,
    zoom: 1,
    pan: { x: 0, y: 0 },
    visibleLimit: 40,
    selectedRelationshipId: null,
    highlightedEntityId: null,
    loading: false,
    error: null,
    fitRequest: 0,
    onNavigate: vi.fn(),
    onSelectRelationship: vi.fn(),
    onCamera: vi.fn(),
    onShowMore: vi.fn(),
    onRetry: vi.fn(),
    ...overrides,
  };
}

afterEach(cleanup);

describe('GraphCanvas', () => {
  it('renders device root groups with counts and navigates on group click', () => {
    const onNavigate = vi.fn();
    render(<GraphCanvas {...props({ onNavigate })} />);
    expect(screen.getByText('DESKTOP-1')).toBeTruthy();
    expect(screen.getByText(/2500 members/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: /Open Processes/ }));
    expect(onNavigate).toHaveBeenCalledWith(
      expect.objectContaining({ id: 'group:processes' }),
    );
  });

  it('process node shows PID/status/CPU/memory/disk/network; parent is Started by', () => {
    const onNavigate = vi.fn();
    render(<GraphCanvas {...props({ graph: chromeGraph, onNavigate })} />);
    expect(screen.getByText('chrome.exe')).toBeTruthy();
    expect(screen.getByText('8640')).toBeTruthy();
    expect(screen.getAllByText('12%').length).toBeGreaterThan(0);
    expect(screen.getAllByText(/Started by/).length).toBeGreaterThan(0);
    // Clicking the parent navigates into its graph (not just selects).
    fireEvent.click(screen.getByRole('button', { name: /Open explorer\.exe/ }));
    expect(onNavigate).toHaveBeenCalledWith(
      expect.objectContaining({ id: 'proc-1000-1735689000000' }),
    );
    // Center click does not navigate away.
    onNavigate.mockClear();
    fireEvent.click(screen.getByRole('button', { name: /Open chrome\.exe/ }));
    expect(onNavigate).not.toHaveBeenCalled();
  });

  it('connection and endpoint nodes are honest about DNS and attribution', () => {
    const connection = entity({
      id: 'conn-1',
      kind: 'connection',
      label: '93.184.216.34:443',
      status: 'established',
      attribution: 'inferred',
      attributes: {
        protocol: 'tcp',
        local_addr: '192.168.1.20',
        local_port: 51000,
        remote_addr: '93.184.216.34',
        remote_port: 443,
        state: 'established',
        bytes_sent: 12345,
        bytes_received: 67890,
        attribution: 'inferred',
      },
    });
    const endpoint = entity({
      id: 'endpoint:93.184.216.34:443',
      kind: 'network_endpoint',
      label: '93.184.216.34:443',
      attributes: {
        address: '93.184.216.34',
        port: 443,
        protocols: ['tcp'],
        connection_count: 1,
        hostname: null,
      },
    });
    const graph = neighborhood(chrome, [connection, endpoint], [
      rel({ id: 'c1', from: chrome.id, to: connection.id, kind: 'CONNECTS_TO', confidence: 0.5, attribution_method: 'pid_time_overlap' }),
      rel({ id: 'c2', from: connection.id, to: endpoint.id, kind: 'CONNECTS_TO' }),
    ]);
    render(<GraphCanvas {...props({ graph })} />);
    expect(screen.getByText('192.168.1.20:51000')).toBeTruthy();
    expect(screen.getByText(/No DNS name observed/)).toBeTruthy();
    expect(screen.getAllByText(/Inferred/).length).toBeGreaterThan(0);
  });

  it('file node shows explicit unknown attribution; service shows start type', () => {
    const file = entity({
      id: 'file:C:\\Users\\a\\notes.txt',
      kind: 'file',
      label: 'notes.txt',
      attribution: 'unknown',
      attributes: {
        path: 'C:\\Users\\a\\notes.txt',
        action: 'modified',
        size_bytes: 2048,
        last_observed_at_ms: 1735689660000,
        associated_process_instance_id: null,
        attribution: 'unknown',
      },
    });
    const service = entity({
      id: 'service:Spooler',
      kind: 'service',
      label: 'Print Spooler',
      status: 'running',
      attribution: 'inferred',
      attributes: { state: 'running', start_type: 'automatic', pid: 1234, attribution: 'inferred' },
    });
    const graph = neighborhood(rootGraph.center, [file, service], [
      rel({ id: 'f1', from: rootGraph.center.id, to: file.id, kind: 'CORRELATED_WITH', confidence: 0.5, attribution_method: 'correlation' }),
      rel({ id: 's1', from: rootGraph.center.id, to: service.id, kind: 'CONTAINS', attribution_method: 'derived_grouping' }),
    ]);
    render(<GraphCanvas {...props({ graph })} />);
    expect(screen.getByText('Attribution unknown')).toBeTruthy();
    expect(screen.getByText('automatic')).toBeTruthy();
    expect(screen.getByText('1234')).toBeTruthy();
  });

  it('bounds rendering at group scale and offers show-more with honest counts', () => {
    const members = Array.from({ length: 100 }, (_, i) =>
      entity({ id: `proc-${i}`, label: `p${i}.exe`, attributes: { pid: i } }),
    );
    const group = entity({
      id: 'group:processes',
      kind: 'group',
      label: 'Processes',
      is_group: true,
      member_count: 2500,
      attributes: { group_kind: 'processes' },
    });
    const graph = neighborhood(
      group,
      members,
      members.map((member) =>
        rel({ id: `r-${member.id}`, from: group.id, to: member.id, attribution_method: 'derived_grouping' }),
      ),
      {
        truncated: true,
        counts: { total_neighbors: 2500, returned_neighbors: 100, omitted_neighbors: 2400 },
      },
    );
    const onShowMore = vi.fn();
    const { container } = render(
      <GraphCanvas {...props({ graph, visibleLimit: 40, onShowMore })} />,
    );
    expect(container.querySelectorAll('.graph-node')).toHaveLength(41);
    expect(screen.getByText(/\+2460 more not shown/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Show more' }));
    expect(onShowMore).toHaveBeenCalled();
  });

  it('empty and error states are explicit, never a blank canvas', () => {
    const empty = neighborhood(chrome, [], []);
    const { rerender } = render(<GraphCanvas {...props({ graph: empty })} />);
    expect(screen.getByText(/No related entities/)).toBeTruthy();
    const onRetry = vi.fn();
    rerender(
      <GraphCanvas {...props({ graph: empty, error: 'unknown entity', onRetry })} />,
    );
    expect(screen.getByRole('alert')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    expect(onRetry).toHaveBeenCalled();
  });

  it('renders Arabic labels with LTR graph coordinates', () => {
    const { container } = render(<GraphCanvas {...props({ lang: 'ar' })} />);
    expect(screen.getByText('العمليات')).toBeTruthy();
    expect(container.querySelector('.graph-canvas')?.getAttribute('dir')).toBe('ltr');
  });
});
