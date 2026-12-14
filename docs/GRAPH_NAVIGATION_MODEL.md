# Graph Navigation Model

How graph exploration state works in the graph-first UI, and how it
maps to the backend `graph_neighborhood` query
(`contracts/json-schema/query-payloads.md`).

## 1. Navigation state

The frontend owns a dedicated navigation stack. Each entry is a full
graph state, not a selection:

```ts
interface GraphNavigationState {
  entityId: string;        // center entity id (exact backend id)
  entityKind: string;      // GraphEntityKind
  entityLabel: string;     // breadcrumb label
  graph: GraphNeighborhood;
  zoom: number;
  pan: { x: number; y: number };
  selectedRelationshipId?: string;
  filters: GraphFilters;   // relationship/entity kind filters
  timestamp?: number;      // historical cursor (at_ms); absent = live
}
```

The stack preserves, per level: current entity, its neighborhood,
zoom, pan, filters, selected relationship, and historical cursor.

## 2. Actions

- `navigateToEntity(entityId)` — query the entity's neighborhood,
  push the current state, make the entity the center.
- `navigateToGroup(groupId)` — same, for a group entity; the result
  lists the group's direct members.
- `goBack()` — pop and restore the previous state **exactly**,
  including camera position, filters, selection, and cursor. Back
  does not refetch-and-hope; the stored state is restored as-is
  (live refresh may then update values in place).
- `goToBreadcrumb(index)` — truncate the stack to that level and
  restore its state exactly.
- `resetToRoot()` — clear the stack to the Device root.
- `restoreGraphState()` — re-apply a stored state (used by Back,
  breadcrumb, and session restore).

Navigation is never implemented by merely changing a `selectedId`.
Clicking a node always enters that node's topology.

## 3. Breadcrumb

The breadcrumb is the current exploration path, e.g.
`Device > Processes > chrome.exe > Network > Connection`. Each
previous entry is clickable and behaves as `goToBreadcrumb(index)`.
The Back button is visible whenever the stack depth is above root.

## 4. Root and drill-down paths

The root center is the Device (host) entity. The frontend requests it
with an empty `center_entity_id` (or the `device` alias) and then
navigates by exact returned ids. Canonical paths:

- Device → `group:processes` → process instance →
  `group:network:<process-id>` → connection → network endpoint.
- Process → `group:child_processes:<process-id>` → child process;
  parent process is a direct neighbor (shown above).
- Process → `group:files:<process-id>` → file (only when file
  attribution is reliable; otherwise files live under the device
  Files group as unattributed).
- Device → `group:services` → service → hosting process (when
  PID-supported) and service dependencies.
- Any entity → its scoped Resources node.

Group entities are derived UI groupings (`is_group: true`,
`member_count` is the true total). Expanding a group lists members
bounded by the query limit; `truncated`/`counts` say exactly how many
were omitted — the UI must surface that, never silently drop nodes.

## 5. Layout and rendering rules

- Focused node in the center; hub-and-spoke / radial composition.
  Parent above when applicable; children below or around;
  network-related nodes on one side, file-related on another, service
  and resource groups around the focus. No rigid fixed columns for
  every kind.
- Readable with ~5–15 direct nodes; larger sets use grouping and
  progressive expansion.
- Stable node placement across live updates; smooth transitions
  between scopes; zoom, pan, fit-to-screen, center-on-focus; edge
  routing; collision avoidance; bounded node/edge counts; lazy
  loading; clustering.
- The renderer displays the focused entity's direct neighborhood —
  never the whole device graph. Default query depth is 1.
- Configurable limits (visible nodes/edges, expansion depth, group
  size) come from centralized constants/config, not literals.
- SVG baseline is retained unless benchmarks prove it insufficient;
  no new graph dependency without documented benefit.

## 6. Live and historical modes

- Live: the focused neighborhood refreshes via the IPC Subscribe
  capability (cursor, replay after reconnect, deduplication,
  backpressure, telemetry-gap indicators), not by re-querying all
  endpoint data every few seconds. Resource metrics may use a
  separately controlled sampling interval.
- Historical: the time-rail cursor sets `at_ms`; the same center is
  reconstructed from temporal relationship validity. The cursor is
  part of navigation state and is restored by Back.
- Selecting a timeline event focuses and highlights the related graph
  node; event details lead to graph context, not a table.

## 7. Search

Global search navigates into the graph: choosing a result pushes the
current state and centers the found entity (with its breadcrumb path
starting from Device when no path is known). Search never opens a
table as the destination.

## 8. Empty, loading, and error states

- Loading: keep the previous graph visible with a subtle progress
  indication; never blank the canvas.
- Empty neighborhood: center node plus an honest empty state naming
  why (no members, collector unavailable, historical instant before
  the entity existed).
- Error (including unknown entity): clear error state with retry and
  Back still functional. A failed query never renders as an empty
  successful graph.
