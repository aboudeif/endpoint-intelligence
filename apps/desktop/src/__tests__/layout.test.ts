import { describe, expect, it } from 'vitest';
import { descendantCount, layoutTopology } from '../layout';
import { LAYOUT } from '../theme';
import type { ProcessInstance } from '../types';

function proc(id: string, pid: number, parent: string | null, name = `${id}.exe`): ProcessInstance {
  return {
    instance_id: id,
    pid,
    parent_instance_id: parent,
    name,
    cpu_percent: 1,
    memory_bytes: 1024,
    disk_read_bps: 0,
    disk_write_bps: 0,
    net_rx_bps: 0,
    net_tx_bps: 0,
    status: 'running',
  };
}

describe('layoutTopology', () => {
  it('places children below parents and centers parents over children', () => {
    const processes = [
      proc('root', 4, null),
      proc('a', 10, 'root'),
      proc('b', 11, 'root'),
      proc('a1', 12, 'a'),
    ];
    const layout = layoutTopology(processes);
    expect(layout.visibleIds).toHaveLength(4);
    expect(layout.edges).toEqual(
      expect.arrayContaining([
        { fromId: 'root', toId: 'a' },
        { fromId: 'root', toId: 'b' },
        { fromId: 'a', toId: 'a1' },
      ]),
    );
    const root = layout.positions.get('root')!;
    const a = layout.positions.get('a')!;
    const b = layout.positions.get('b')!;
    expect(a.y).toBeGreaterThan(root.y);
    expect(root.x).toBeCloseTo((a.x + b.x) / 2);
    expect(layout.width).toBeGreaterThanOrEqual(LAYOUT.nodeWidth);
  });

  it('hides descendants of collapsed nodes', () => {
    const processes = [proc('root', 4, null), proc('a', 10, 'root'), proc('a1', 12, 'a')];
    const layout = layoutTopology(processes, new Set(['a']));
    expect(layout.visibleIds).toEqual(['root', 'a']);
    expect(descendantCount(processes, 'root')).toBe(2);
  });

  it('treats orphans and cycles as roots without hanging', () => {
    const processes = [proc('x', 1, 'y'), proc('y', 2, 'x'), proc('orphan', 3, 'missing')];
    const layout = layoutTopology(processes);
    expect(new Set(layout.visibleIds).size).toBe(3);
  });

  it('handles an empty process list', () => {
    const layout = layoutTopology([]);
    expect(layout.visibleIds).toEqual([]);
    expect(layout.edges).toEqual([]);
  });
});
