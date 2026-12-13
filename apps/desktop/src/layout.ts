/**
 * Hierarchical topology layout: parents centered over their children,
 * roots laid out left-to-right, depth top-to-bottom (mockup 02).
 * Pure and unit-tested; rendering lives in components/Topology.tsx.
 */
import { LAYOUT } from './theme';
import type { ProcessInstance } from './types';

export interface NodePosition {
  x: number;
  y: number;
  depth: number;
}

export interface LayoutEdge {
  fromId: string;
  toId: string;
}

export interface TopologyLayout {
  positions: Map<string, NodePosition>;
  edges: LayoutEdge[];
  width: number;
  height: number;
  visibleIds: string[];
}

export function layoutTopology(
  processes: ProcessInstance[],
  collapsed: ReadonlySet<string> = new Set(),
): TopologyLayout {
  const byId = new Map(processes.map((p) => [p.instance_id, p]));
  const children = new Map<string, ProcessInstance[]>();
  const roots: ProcessInstance[] = [];

  for (const proc of processes) {
    const parentId = proc.parent_instance_id;
    if (parentId && parentId !== proc.instance_id && byId.has(parentId)) {
      const list = children.get(parentId) ?? [];
      list.push(proc);
      children.set(parentId, list);
    } else {
      roots.push(proc);
    }
  }
  const byNameThenPid = (a: ProcessInstance, b: ProcessInstance) =>
    a.name.localeCompare(b.name) || a.pid - b.pid;
  roots.sort(byNameThenPid);
  for (const list of children.values()) list.sort(byNameThenPid);

  const positions = new Map<string, NodePosition>();
  const edges: LayoutEdge[] = [];
  const visibleIds: string[] = [];
  const visited = new Set<string>();
  let nextLeafX = 0;
  let maxDepth = 0;

  const stepX = LAYOUT.nodeWidth + LAYOUT.nodeGapX;
  const stepY = LAYOUT.nodeHeight + LAYOUT.nodeGapY;

  const markHidden = (proc: ProcessInstance): void => {
    for (const kid of children.get(proc.instance_id) ?? []) {
      if (visited.has(kid.instance_id)) continue;
      visited.add(kid.instance_id);
      markHidden(kid);
    }
  };

  const place = (proc: ProcessInstance, depth: number): number => {
    visited.add(proc.instance_id);
    visibleIds.push(proc.instance_id);
    maxDepth = Math.max(maxDepth, depth);
    if (collapsed.has(proc.instance_id)) markHidden(proc);
    const kids = collapsed.has(proc.instance_id)
      ? []
      : (children.get(proc.instance_id) ?? []).filter((k) => !visited.has(k.instance_id));
    let x: number;
    if (kids.length === 0) {
      x = nextLeafX;
      nextLeafX += stepX;
    } else {
      const childXs = kids.map((kid) => {
        edges.push({ fromId: proc.instance_id, toId: kid.instance_id });
        return place(kid, depth + 1);
      });
      x = (childXs[0] + childXs[childXs.length - 1]) / 2;
    }
    positions.set(proc.instance_id, { x, y: depth * stepY, depth });
    return x;
  };

  for (const root of roots) {
    if (!visited.has(root.instance_id)) place(root, 0);
  }
  // Cycle safety: anything unreachable (parent cycle) becomes its own root.
  for (const proc of processes) {
    if (!visited.has(proc.instance_id)) place(proc, 0);
  }

  const width = Math.max(nextLeafX - LAYOUT.nodeGapX, LAYOUT.nodeWidth);
  const height = (maxDepth + 1) * LAYOUT.nodeHeight + maxDepth * LAYOUT.nodeGapY;
  return { positions, edges, width, height, visibleIds };
}

/** IDs of all descendants of a process (for collapse badges). */
export function descendantCount(
  processes: ProcessInstance[],
  rootId: string,
): number {
  const children = new Map<string, string[]>();
  for (const proc of processes) {
    if (proc.parent_instance_id) {
      const list = children.get(proc.parent_instance_id) ?? [];
      list.push(proc.instance_id);
      children.set(proc.parent_instance_id, list);
    }
  }
  let count = 0;
  const stack = [...(children.get(rootId) ?? [])];
  const seen = new Set<string>();
  while (stack.length) {
    const id = stack.pop() as string;
    if (seen.has(id)) continue;
    seen.add(id);
    count += 1;
    stack.push(...(children.get(id) ?? []));
  }
  return count;
}
