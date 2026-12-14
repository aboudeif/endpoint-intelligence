# UX Design Spec — Graph-First Endpoint Intelligence

Status: **active visual contract** (graph-first redesign, approved
2026-12-14). This spec supersedes the dashboard/ribbon visual contract
in the earlier mockups (`docs/mockups/01-process-graph.png`,
`02-main-workspace.png` — retained as historical references only, see
`docs/mockups/README.md`). The governing redesign plan is the
graph-first plan pinned with this change; `SOURCE_OF_TRUTH.md` keeps
the original comprehensive plan and records the supersession.

## 1. Product experience (non-negotiable)

The graph is the application. The user understands the device by
looking at connected visual nodes, clicks any node to enter its own
topology, explores its direct neighbors, and returns through Back.
The experience must be understandable to a non-specialist without
removing real technical information.

Main interaction:

1. A focused entity is displayed in the center.
2. Its directly related entities are displayed around it.
3. Important properties are displayed inside each node.
4. Clicking a node navigates into that entity's topology.
5. The clicked entity becomes the new center; its direct neighbors
   become the new surrounding nodes.
6. Back restores the previous graph state exactly.

Example: Device → Processes → chrome.exe → Network → HTTPS Connection
→ Remote Endpoint → Flow → Packet Metadata. This is graph navigation,
not opening a new window.

## 2. What must not exist in the primary experience

- Permanent left navigation sidebar.
- Permanent right-side process inspector / details panel.
- Multiple dashboard metric panels or competing cards/widgets.
- Separate process / network / file tables as primary pages.
- Large persistent AI panel.
- Large persistent timeline table.
- A ribbon of sections that switches between tables and panels.

Do not recreate the old dashboard in a new palette. Secondary
capabilities (timeline, AI help, investigation) are contextual and
return the user to the same graph context. Backend capabilities are
not deleted because their table views are removed.

## 3. Visual design

Approved direction: modern, minimalist, Apple-inspired, clean white.

- Clean white background, very light neutral surfaces.
- Modern system typography.
- Blue as the primary interaction color; restrained secondary colors
  for relationship types (never color alone — see
  `GRAPH_ENTITY_VISUAL_MAPPING.md`).
- Minimal borders, very subtle shadows, rounded node cards.
- Simple recognizable icons, clear hierarchy, generous canvas space.

Avoid: glassmorphism, neon, gradients, excessive shadows, decorative
animations, dense information panels, decorative cards.

## 4. Main screen layout (only three primary elements)

### A. Minimal header

- Application identity.
- Back button — visible whenever the current graph is not the root.
- Breadcrumb path (each previous entry clickable), e.g.
  `Device > Processes > chrome.exe`.
- Live / Paused indicator.
- Optional global search (search navigates into the graph).
- Settings access.

### B. Full-window graph canvas

Occupies almost the entire window. The focused entity is prominent in
the center; direct relationships and related entity groups are
arranged around it (hub-and-spoke / radial; see
`GRAPH_NAVIGATION_MODEL.md` for layout rules).

### C. Compact bottom controls

Minimal floating or attached toolbar: Zoom Out, current zoom,
Zoom In, Fit Graph, Topology, Activity, AI Help. These controls must
not become another dashboard or persistent panel.

## 5. Node information principle

A node contains its most useful direct information; density fits the
entity type. Production values come from actual collector payloads —
illustrative values never ship. Unknown values are shown as unknown,
never replaced with invented measurements. Missing collectors produce
honest unavailable states. Per-kind node contents are specified in
`GRAPH_ENTITY_VISUAL_MAPPING.md`.

## 6. Timeline and AI (contextual, not panels)

- Timeline: compact collapsible time rail with event markers, cursor,
  playback, live/historical mode, telemetry-gap visibility. Selecting
  an event focuses/highlights the related graph node; historical mode
  reconstructs the focused graph at the cursor (`at_ms`).
- AI Help: contextual graph tool. Context = current focus, direct
  neighbors, selected relationships, event history, metrics,
  attribution confidence, evidence references, collection limits.
  Actions: explain this node/relationship, analyze this behavior,
  generate evidence-backed prompt, copy prompt, ask local AI, ask
  cloud AI only with explicit consent. AI must not invent missing
  relationships or measurements; observation vs inference is always
  distinguished.

## 7. Localization

English is the primary visual reference. Arabic and English are both
supported; Arabic uses correct RTL text direction while graph
coordinates and network endpoint values retain LTR rendering. Do not
mix Arabic and English arbitrarily within one UI label.

## 8. Visual acceptance criteria

At application startup:

- [ ] The graph is the dominant element.
- [ ] No persistent sidebar exists.
- [ ] No persistent inspector/details panel exists.
- [ ] No table is shown.
- [ ] No dashboard grid is shown.
- [ ] No large AI panel is shown.
- [ ] The main node (Device) and its immediate relationships
      (Processes / Network / Files / Services groups, Resources) are
      understandable at a glance.
- [ ] Back and breadcrumb are immediately discoverable (Back appears
      as soon as the user leaves the root).

Interaction acceptance:

- [ ] Clicking a Process / Connection / File / Service opens its own
      graph; clicking a group shows its direct members.
- [ ] Back restores the previous graph exactly (camera, filters,
      selection, historical cursor).
- [ ] Breadcrumb returns to earlier graph scopes.
- [ ] Every visible node is real collected data or an explicitly
      marked UI grouping node; every visible relationship is a backend
      relationship or a clearly labeled derived association.
- [ ] PID reuse never merges separate process instances.
- [ ] Inferred links carry visible attribution indicators.
- [ ] The canvas never renders thousands of detailed nodes at once
      (bounded neighborhoods, grouping, truncation counts shown).

Final principle: **One graph. One focused entity. Direct
relationships. Progressive exploration. One Back button.**
