/**
 * Hierarchical topology layout: parents centered over their children,
 * roots laid out left-to-right, depth top-to-bottom (mockup 02).
 *
 * Real machines can return thousands of processes. Rendering every node
 * creates tens of thousands of DOM nodes and a canvas hundreds of
 * thousands of CSS pixels wide, which can freeze/blank the WebView.
 * Callers therefore pass explicit visible-node, leaf, and depth budgets;
 * omitted processes are reported through hidden counts (plan §4.7 lazy
 * expansion/clustering) instead of being silently dropped. The selected
 * process and a compressed ancestor path are prioritized so search and
 * selection can still focus any process. Pure and unit-tested.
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
  totalCount: number;
  hiddenCount: number;
  hiddenDescendantCounts: Map<string, number>;
  renderedLeafCount: number;
}

export interface TopologyLayoutOptions {
  maxVisibleNodes?: number;
  maxLeafNodes?: number;
  maxDepth?: number;
  focusId?: string | null;
}

interface GraphIndex {
  byId: Map<string, ProcessInstance>;
  children: Map<string, ProcessInstance[]>;
  roots: ProcessInstance[];
  descendantCounts: Map<string, number>;
}

function compareProcesses(a: ProcessInstance, b: ProcessInstance): number {
  return String(a.name ?? '').localeCompare(String(b.name ?? '')) || a.pid - b.pid;
}

function indexProcesses(processes: ProcessInstance[]): GraphIndex {
  const byId = new Map<string, ProcessInstance>();
  for (const proc of processes) {
    if (proc.instance_id && !byId.has(proc.instance_id)) byId.set(proc.instance_id, proc);
  }

  const children = new Map<string, ProcessInstance[]>();
  const roots: ProcessInstance[] = [];
  for (const proc of byId.values()) {
    const parentId = proc.parent_instance_id;
    if (parentId && parentId !== proc.instance_id && byId.has(parentId)) {
      const list = children.get(parentId) ?? [];
      list.push(proc);
      children.set(parentId, list);
    } else {
      roots.push(proc);
    }
  }
  roots.sort(compareProcesses);
  for (const list of children.values()) list.sort(compareProcesses);

  // Iterative post-order descendant counts. The visiting set makes parent
  // cycles terminate; counts inside a cycle are a bounded approximation,
  // which is sufficient for collapse badges and never affects identity.
  const descendantCounts = new Map<string, number>();
  for (const start of byId.values()) {
    if (descendantCounts.has(start.instance_id)) continue;
    const stack: { proc: ProcessInstance; expanded: boolean }[] = [
      { proc: start, expanded: false },
    ];
    const visiting = new Set<string>();
    while (stack.length > 0) {
      const frame = stack[stack.length - 1];
      const id = frame.proc.instance_id;
      if (!frame.expanded) {
        if (descendantCounts.has(id) || visiting.has(id)) {
          stack.pop();
          continue;
        }
        visiting.add(id);
        frame.expanded = true;
        for (const kid of children.get(id) ?? []) {
          if (!descendantCounts.has(kid.instance_id) && !visiting.has(kid.instance_id)) {
            stack.push({ proc: kid, expanded: false });
          }
        }
        continue;
      }
      stack.pop();
      visiting.delete(id);
      let count = 0;
      for (const kid of children.get(id) ?? []) {
        count += 1 + (descendantCounts.get(kid.instance_id) ?? 0);
      }
      descendantCounts.set(id, count);
    }
  }

  return { byId, children, roots, descendantCounts };
}

function ancestorPath(index: GraphIndex, focusId: string | null | undefined): ProcessInstance[] {
  if (!focusId || !index.byId.has(focusId)) return [];
  const path: ProcessInstance[] = [];
  const seen = new Set<string>();
  let current: ProcessInstance | undefined = index.byId.get(focusId);
  while (current && !seen.has(current.instance_id)) {
    seen.add(current.instance_id);
    path.push(current);
    const parentId = current.parent_instance_id;
    current = parentId ? index.byId.get(parentId) : undefined;
  }
  return path.reverse();
}

export function layoutTopology(
  processes: ProcessInstance[],
  collapsed: ReadonlySet<string> = new Set(),
  options: TopologyLayoutOptions = {},
): TopologyLayout {
  const index = indexProcesses(processes);
  const maxVisibleNodes = Math.max(1, options.maxVisibleNodes ?? Number.POSITIVE_INFINITY);
  const maxLeafNodes = Math.max(1, options.maxLeafNodes ?? Number.POSITIVE_INFINITY);
  const maxDepth = Math.max(0, options.maxDepth ?? Number.POSITIVE_INFINITY);

  const focusPath = ancestorPath(index, options.focusId);
  const focus = focusPath[focusPath.length - 1];
  // Compress very deep ancestor chains: keep the root plus the nearest
  // ancestors that fit the depth budget. Omitted ancestors remain in the
  // hidden count and in the root's hidden-descendant badge.
  const forcedPath =
    focusPath.length <= maxDepth + 1
      ? focusPath
      : [focusPath[0], ...focusPath.slice(-Math.max(1, maxDepth))];
  const forcedIds = new Set(forcedPath.map((p) => p.instance_id));
  const omittedAncestorIds = new Set(
    focusPath.map((p) => p.instance_id).filter((id) => !forcedIds.has(id)),
  );

  const visible = new Set<string>();
  const frontier = new Set<string>();

  const include = (proc: ProcessInstance, force = false): boolean => {
    const id = proc.instance_id;
    if (visible.has(id)) return true;
    if (omittedAncestorIds.has(id)) return false;
    if (!force && visible.size >= maxVisibleNodes) return false;

    const parentId = proc.parent_instance_id;
    const parentVisible = Boolean(parentId && visible.has(parentId));
    const nextFrontierSize = frontier.size + (parentVisible && parentId && frontier.has(parentId) ? 0 : 1);
    if (!force && nextFrontierSize > maxLeafNodes) return false;

    visible.add(id);
    if (parentId) frontier.delete(parentId);
    frontier.add(id);
    return true;
  };

  for (const proc of forcedPath) include(proc, true);

  // Deterministic DFS order. Focus subtree first, then every root, then
  // cycle-only components. A node whose parent was omitted by budget or
  // user collapse is not expanded unless it is on the forced focus path;
  // this is the lazy-expansion frontier shown to the user.
  const visitedOrder = new Set<string>();
  const visitSubtree = (start: ProcessInstance, startDepth: number, treatStartAsRoot = false) => {
    const stack: { proc: ProcessInstance; depth: number }[] = [
      { proc: start, depth: startDepth },
    ];
    while (stack.length > 0) {
      const { proc, depth } = stack.pop() as { proc: ProcessInstance; depth: number };
      const id = proc.instance_id;
      if (visitedOrder.has(id)) continue;
      visitedOrder.add(id);

      const parentId = proc.parent_instance_id;
      const parentVisible = Boolean(parentId && visible.has(parentId));
      const isRoot =
        (treatStartAsRoot && proc === start) ||
        !parentId ||
        !index.byId.has(parentId) ||
        parentId === id;
      const canInclude =
        forcedIds.has(id) ||
        ((isRoot || parentVisible) && depth <= maxDepth && include(proc));

      if (!canInclude || collapsed.has(id)) continue;
      const kids = index.children.get(id) ?? [];
      for (let i = kids.length - 1; i >= 0; i -= 1) {
        stack.push({ proc: kids[i], depth: depth + 1 });
      }
    }
  };

  if (focus) visitSubtree(focus, Math.max(0, forcedPath.length - 1));
  for (const root of index.roots) visitSubtree(root, 0);

  // Anything not reachable from a root belongs to a parent cycle. Treat
  // one member as a root; descendants hidden by collapse/budget are
  // reachable from roots and must not be resurrected here.
  const reachableFromRoots = new Set<string>();
  const reachStack = [...index.roots];
  while (reachStack.length > 0) {
    const proc = reachStack.pop() as ProcessInstance;
    if (reachableFromRoots.has(proc.instance_id)) continue;
    reachableFromRoots.add(proc.instance_id);
    reachStack.push(...(index.children.get(proc.instance_id) ?? []));
  }
  for (const proc of index.byId.values()) {
    if (!visitedOrder.has(proc.instance_id) && !reachableFromRoots.has(proc.instance_id)) {
      visitSubtree(proc, 0, true);
    }
  }

  // Visible tree: parent is the nearest visible ancestor. This matters
  // for a compressed focus path and for cycle components.
  const visibleChildren = new Map<string, ProcessInstance[]>();
  const visibleRoots: ProcessInstance[] = [];
  const visibleParent = new Map<string, string>();
  for (const id of visible) {
    const proc = index.byId.get(id) as ProcessInstance;
    let parentId = proc.parent_instance_id;
    const seen = new Set<string>([id]);
    while (parentId && !visible.has(parentId) && !seen.has(parentId)) {
      seen.add(parentId);
      parentId = index.byId.get(parentId)?.parent_instance_id;
    }
    // Break parent cycles in the visible tree: assigning this parent must
    // not create a loop, otherwise the whole cycle has no root to place.
    let createsCycle = false;
    if (parentId && parentId !== id && visible.has(parentId)) {
      const chainSeen = new Set<string>();
      let cursor: string | undefined = parentId;
      while (cursor && !chainSeen.has(cursor)) {
        if (cursor === id) {
          createsCycle = true;
          break;
        }
        chainSeen.add(cursor);
        cursor = visibleParent.get(cursor);
      }
    }
    if (parentId && parentId !== id && visible.has(parentId) && !createsCycle) {
      visibleParent.set(id, parentId);
      const list = visibleChildren.get(parentId) ?? [];
      list.push(proc);
      visibleChildren.set(parentId, list);
    } else {
      visibleRoots.push(proc);
    }
  }
  visibleRoots.sort(compareProcesses);
  for (const list of visibleChildren.values()) list.sort(compareProcesses);

  const positions = new Map<string, NodePosition>();
  const edges: LayoutEdge[] = [];
  const visibleIds: string[] = [];
  const visibleDescendantCounts = new Map<string, number>();
  const stepX = LAYOUT.nodeWidth + LAYOUT.nodeGapX;
  const stepY = LAYOUT.nodeHeight + LAYOUT.nodeGapY;
  let nextLeafX = 0;
  let maxVisibleDepth = 0;
  let renderedLeafCount = 0;

  // Iterative post-order placement: deep chains cannot overflow the stack.
  for (const root of visibleRoots) {
    const stack: { proc: ProcessInstance; depth: number; expanded: boolean }[] = [
      { proc: root, depth: 0, expanded: false },
    ];
    const inStack = new Set<string>();
    while (stack.length > 0) {
      const frame = stack[stack.length - 1];
      const id = frame.proc.instance_id;
      if (!frame.expanded) {
        if (positions.has(id) || inStack.has(id)) {
          stack.pop();
          continue;
        }
        inStack.add(id);
        frame.expanded = true;
        visibleIds.push(id);
        maxVisibleDepth = Math.max(maxVisibleDepth, frame.depth);
        const kids = (visibleChildren.get(id) ?? []).filter((kid) => !positions.has(kid.instance_id));
        for (let i = kids.length - 1; i >= 0; i -= 1) {
          edges.push({ fromId: id, toId: kids[i].instance_id });
          stack.push({ proc: kids[i], depth: frame.depth + 1, expanded: false });
        }
        continue;
      }
      stack.pop();
      inStack.delete(id);
      const kids = (visibleChildren.get(id) ?? []).filter((kid) => positions.has(kid.instance_id));
      let x: number;
      if (kids.length === 0) {
        x = nextLeafX;
        nextLeafX += stepX;
        renderedLeafCount += 1;
      } else {
        const first = positions.get(kids[0].instance_id) as NodePosition;
        const last = positions.get(kids[kids.length - 1].instance_id) as NodePosition;
        x = (first.x + last.x) / 2;
      }
      positions.set(id, { x, y: frame.depth * stepY, depth: frame.depth });
      visibleDescendantCounts.set(
        id,
        kids.reduce((sum, kid) => sum + 1 + (visibleDescendantCounts.get(kid.instance_id) ?? 0), 0),
      );
    }
  }

  const hiddenDescendantCounts = new Map<string, number>();
  for (const id of visible) {
    const hidden =
      (index.descendantCounts.get(id) ?? 0) - (visibleDescendantCounts.get(id) ?? 0);
    if (hidden > 0) hiddenDescendantCounts.set(id, hidden);
  }

  return {
    positions,
    edges,
    width: Math.max(nextLeafX - LAYOUT.nodeGapX, LAYOUT.nodeWidth),
    height: (maxVisibleDepth + 1) * LAYOUT.nodeHeight + maxVisibleDepth * LAYOUT.nodeGapY,
    visibleIds,
    totalCount: index.byId.size,
    hiddenCount: Math.max(0, index.byId.size - visibleIds.length),
    hiddenDescendantCounts,
    renderedLeafCount,
  };
}

/** IDs of all descendants of a process (for collapse badges). */
export function descendantCount(
  processes: ProcessInstance[],
  rootId: string,
): number {
  return indexProcesses(processes).descendantCounts.get(rootId) ?? 0;
}
