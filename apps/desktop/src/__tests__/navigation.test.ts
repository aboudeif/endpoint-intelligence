import { describe, expect, it } from 'vitest';
import {
  breadcrumbOf,
  createStack,
  goBack,
  goToBreadcrumb,
  isRoot,
  layoutNeighborhood,
  makeNavState,
  navigateToEntity,
  navigateToGroup,
  resetToRoot,
  updateCurrent,
} from '../graph';
import { chrome, chromeGraph, processesGroup, rootGraph, neighborhood, entity, rel } from './fixtures';

describe('navigation state machine', () => {
  it('pushes on navigate and Back restores exact camera/filters/cursor/selection', () => {
    let stack = createStack(
      makeNavState(rootGraph, {
        zoom: 1.45,
        pan: { x: 120, y: -40 },
        filters: { entityKinds: ['group'], relationshipKinds: ['CONTAINS'] },
        selectedRelationshipId: 'r1',
        timestamp: 1735689600000,
        visibleLimit: 60,
      }),
    );
    expect(isRoot(stack)).toBe(true);

    const groupGraph = neighborhood(processesGroup, [chrome], [
      rel({ id: 'g1', from: processesGroup.id, to: chrome.id, attribution_method: 'derived_grouping' }),
    ]);
    stack = navigateToGroup(stack, makeNavState(groupGraph));
    stack = updateCurrent(stack, { zoom: 0.8, pan: { x: 5, y: 6 } });
    stack = navigateToEntity(stack, makeNavState(chromeGraph));
    expect(breadcrumbOf(stack).map((level) => level.entityLabel)).toEqual([
      'DESKTOP-1',
      'Processes',
      'chrome.exe',
    ]);

    stack = goBack(stack);
    expect(stack.current.entityId).toBe('group:processes');
    expect(stack.current.zoom).toBe(0.8);
    expect(stack.current.pan).toEqual({ x: 5, y: 6 });

    stack = goBack(stack);
    expect(isRoot(stack)).toBe(true);
    expect(stack.current.zoom).toBe(1.45);
    expect(stack.current.pan).toEqual({ x: 120, y: -40 });
    expect(stack.current.filters).toEqual({
      entityKinds: ['group'],
      relationshipKinds: ['CONTAINS'],
    });
    expect(stack.current.selectedRelationshipId).toBe('r1');
    expect(stack.current.timestamp).toBe(1735689600000);
    expect(stack.current.visibleLimit).toBe(60);
    expect(stack.current.graph).toBe(rootGraph);

    // Back at root is a no-op.
    expect(goBack(stack)).toBe(stack);
  });

  it('breadcrumb truncates to the chosen level; reset returns to root', () => {
    let stack = createStack(makeNavState(rootGraph));
    stack = navigateToGroup(stack, makeNavState(neighborhood(processesGroup, [], [])));
    stack = navigateToEntity(stack, makeNavState(chromeGraph));
    const atGroup = goToBreadcrumb(stack, 1);
    expect(atGroup.current.entityId).toBe('group:processes');
    expect(atGroup.history).toHaveLength(1);
    expect(resetToRoot(stack).current.entityId).toBe(rootGraph.center.id);
    expect(goToBreadcrumb(stack, 99)).toBe(stack);
  });
});

describe('radial layout', () => {
  it('is deterministic and places parent above, network right, children below', () => {
    const first = layoutNeighborhood(chromeGraph, 40);
    const second = layoutNeighborhood(chromeGraph, 40);
    expect(first).toEqual(second);
    const byId = new Map(first.placed.map((node) => [node.entity.id, node]));
    expect(byId.get('proc-1000-1735689000000')!.y).toBeLessThan(0);
    expect(byId.get(`group:network:${chrome.id}`)!.x).toBeGreaterThan(0);
    expect(byId.get(`group:child_processes:${chrome.id}`)!.y).toBeGreaterThan(0);
    expect(first.hiddenCount).toBe(0);
  });

  it('bounds visible nodes and reports the hidden remainder honestly', () => {
    const members = Array.from({ length: 100 }, (_, i) =>
      entity({ id: `proc-${i}`, label: `p${String(i).padStart(3, '0')}.exe` }),
    );
    const graph = neighborhood(
      processesGroup,
      members,
      members.map((member) =>
        rel({ id: `r-${member.id}`, from: processesGroup.id, to: member.id, attribution_method: 'derived_grouping' }),
      ),
      {
        truncated: true,
        counts: { total_neighbors: 2500, returned_neighbors: 100, omitted_neighbors: 2400 },
      },
    );
    const layout = layoutNeighborhood(graph, 40);
    expect(layout.placed).toHaveLength(40);
    expect(layout.hiddenCount).toBe(60);
    // No two placed nodes share a position.
    const positions = new Set(layout.placed.map((node) => `${node.x},${node.y}`));
    expect(positions.size).toBe(40);
  });
});
