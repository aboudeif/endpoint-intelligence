import { useEffect, useMemo, useRef } from 'react';
import { MAX_VISIBLE_EDGES, type Language } from '../constants';
import { avatarHue, initials } from '../format';
import {
  clampZoom,
  edgeStyle,
  entityDisplayLabel,
  fitZoom,
  kindGlyph,
  kindLabelKey,
  layoutNeighborhood,
  nodeLines,
  relationshipLabel,
  type PlacedNode,
} from '../graph';
import { translate } from '../i18n';
import { LAYOUT } from '../theme';
import type { GraphEntity, GraphNeighborhood, GraphRelationship } from '../types';

export interface GraphCanvasProps {
  lang: Language;
  graph: GraphNeighborhood;
  zoom: number;
  pan: { x: number; y: number };
  visibleLimit: number;
  selectedRelationshipId: string | null;
  highlightedEntityId: string | null;
  loading: boolean;
  error: string | null;
  /** Increment to request fit-to-screen; 0 = no request yet. */
  fitRequest: number;
  onNavigate: (entity: GraphEntity) => void;
  onSelectRelationship: (rel: GraphRelationship | null) => void;
  onCamera: (zoom: number, pan: { x: number; y: number }) => void;
  onShowMore: () => void;
  onRetry: () => void;
}

const MAX_NODE_LINES = 6;
const WHEEL_ZOOM_FACTOR = 0.0015;
const EDGE_HIT_WIDTH = 14;

function NodeCard({
  entity,
  lang,
  center,
  highlighted,
  onNavigate,
}: {
  entity: GraphEntity;
  lang: Language;
  center: boolean;
  highlighted: boolean;
  onNavigate: (entity: GraphEntity) => void;
}) {
  const t = (key: Parameters<typeof translate>[1]) => translate(lang, key);
  const label = entityDisplayLabel(entity, lang);
  const lines = nodeLines(entity, lang).slice(0, MAX_NODE_LINES);
  const isProcess = entity.kind === 'process_instance';
  const status = entity.status;
  return (
    <button
      type="button"
      className={`graph-node kind-${entity.kind}${center ? ' is-center' : ''}${highlighted ? ' is-highlighted' : ''}`}
      style={{
        width: center ? LAYOUT.centerWidth : LAYOUT.nodeWidth,
        minHeight: center ? LAYOUT.centerHeight : LAYOUT.nodeHeight,
      }}
      aria-label={`${t('openNode')} ${label}`}
      data-entity-id={entity.id}
      data-kind={entity.kind}
      onClick={(event) => {
        event.stopPropagation();
        if (!center) onNavigate(entity);
      }}
    >
      <span className="node-head">
        {isProcess ? (
          <span
            className="node-avatar"
            style={{ background: `hsl(${avatarHue(label)} 65% 88%)` }}
            aria-hidden="true"
          >
            {initials(label)}
          </span>
        ) : (
          <span className="node-glyph" aria-hidden="true">
            {kindGlyph(entity)}
          </span>
        )}
        <span className="node-title">
          <span className="node-label" dir="auto" title={label}>
            {label}
          </span>
          <span className="node-kind">
            {center ? t('centerNode') : t(kindLabelKey(entity.kind))}
            {entity.is_group && entity.member_count != null
              ? ` · ${entity.member_count} ${t('members')}`
              : ''}
          </span>
        </span>
        {status ? (
          <span
            className={`status-dot status-${status}`}
            title={status}
            aria-hidden="true"
          />
        ) : null}
      </span>
      <span className="node-lines">
        {lines.map((line) => (
          <span className="node-line" key={line.label}>
            <span className="node-line-label">{line.label}</span>
            <span className="node-line-value" dir={line.ltr ? 'ltr' : 'auto'}>
              {line.value}
            </span>
          </span>
        ))}
      </span>
    </button>
  );
}

/**
 * Generic graph canvas (Task E): centered focus, hub-and-spoke radial
 * layout, typed node cards, directed labeled edges whose line style
 * distinguishes observed/inferred/derived, click-to-navigate, bounded
 * rendering with honest hidden counts, zoom/pan/fit.
 */
export function GraphCanvas(props: GraphCanvasProps) {
  const {
    lang,
    graph,
    zoom,
    pan,
    visibleLimit,
    selectedRelationshipId,
    highlightedEntityId,
    loading,
    error,
    fitRequest,
    onNavigate,
    onSelectRelationship,
    onCamera,
    onShowMore,
    onRetry,
  } = props;
  const t = (key: Parameters<typeof translate>[1]) => translate(lang, key);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const dragRef = useRef<{ x: number; y: number; panX: number; panY: number } | null>(null);
  const lastFitRef = useRef(0);

  const layout = useMemo(
    () => layoutNeighborhood(graph, visibleLimit),
    [graph, visibleLimit],
  );
  const placedById = useMemo(() => {
    const map = new Map<string, PlacedNode>();
    for (const node of layout.placed) map.set(node.entity.id, node);
    return map;
  }, [layout]);

  const edges = useMemo(() => {
    const visibleIds = new Set([graph.center.id, ...placedById.keys()]);
    return graph.relationships
      .filter((rel) => visibleIds.has(rel.from) && visibleIds.has(rel.to))
      .slice(0, MAX_VISIBLE_EDGES);
  }, [graph, placedById]);

  useEffect(() => {
    if (fitRequest === 0 || fitRequest === lastFitRef.current) return;
    lastFitRef.current = fitRequest;
    const container = containerRef.current;
    if (!container) return;
    onCamera(fitZoom(layout.placed, container.clientWidth, container.clientHeight), {
      x: 0,
      y: 0,
    });
  }, [fitRequest, layout, onCamera]);

  const omitted = graph.counts.omitted_neighbors ?? 0;
  const hiddenTotal = layout.hiddenCount + omitted;

  return (
    <div
      ref={containerRef}
      className="graph-canvas"
      dir="ltr"
      data-testid="graph-canvas"
      onPointerDown={(event) => {
        if ((event.target as HTMLElement).closest('.graph-node, .edge-label, .canvas-overlay')) {
          return;
        }
        dragRef.current = { x: event.clientX, y: event.clientY, panX: pan.x, panY: pan.y };
        (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
      }}
      onPointerMove={(event) => {
        const drag = dragRef.current;
        if (!drag) return;
        onCamera(zoom, {
          x: drag.panX + (event.clientX - drag.x),
          y: drag.panY + (event.clientY - drag.y),
        });
      }}
      onPointerUp={() => {
        dragRef.current = null;
      }}
      onWheel={(event) => {
        onCamera(clampZoom(zoom * (1 - event.deltaY * WHEEL_ZOOM_FACTOR)), pan);
      }}
      onClick={(event) => {
        if (!(event.target as HTMLElement).closest('.graph-node, .edge-label')) {
          onSelectRelationship(null);
        }
      }}
    >
      <div
        className="graph-world"
        style={{
          transform: `translate(calc(50% + ${pan.x}px), calc(50% + ${pan.y}px)) scale(${zoom})`,
        }}
      >
        <svg className="graph-edges" aria-hidden="true">
          <defs>
            <marker
              id="edge-arrow"
              viewBox="0 0 10 10"
              refX="9"
              refY="5"
              markerWidth="7"
              markerHeight="7"
              orient="auto-start-reverse"
            >
              <path d="M 0 0 L 10 5 L 0 10 z" className="edge-arrow-head" />
            </marker>
          </defs>
          {edges.map((rel) => {
            const from =
              rel.from === graph.center.id
                ? { x: 0, y: 0 }
                : placedById.get(rel.from);
            const to =
              rel.to === graph.center.id ? { x: 0, y: 0 } : placedById.get(rel.to);
            if (!from || !to) return null;
            const style = edgeStyle(rel);
            const selected = rel.id === selectedRelationshipId;
            return (
              <g key={rel.id}>
                <line
                  x1={from.x}
                  y1={from.y}
                  x2={to.x}
                  y2={to.y}
                  className={`edge edge-${style}${selected ? ' is-selected' : ''}`}
                  markerEnd="url(#edge-arrow)"
                />
                <line
                  x1={from.x}
                  y1={from.y}
                  x2={to.x}
                  y2={to.y}
                  stroke="transparent"
                  strokeWidth={EDGE_HIT_WIDTH}
                  onClick={(event) => {
                    event.stopPropagation();
                    onSelectRelationship(rel);
                  }}
                >
                  <title>{relationshipLabel(rel, graph.center.id, lang)}</title>
                </line>
              </g>
            );
          })}
        </svg>

        {edges.map((rel) => {
          const from =
            rel.from === graph.center.id ? { x: 0, y: 0 } : placedById.get(rel.from);
          const to = rel.to === graph.center.id ? { x: 0, y: 0 } : placedById.get(rel.to);
          if (!from || !to) return null;
          const style = edgeStyle(rel);
          return (
            <button
              key={`label-${rel.id}`}
              type="button"
              className={`edge-label edge-label-${style}${rel.id === selectedRelationshipId ? ' is-selected' : ''}`}
              style={{ left: (from.x + to.x) / 2, top: (from.y + to.y) / 2 }}
              onClick={(event) => {
                event.stopPropagation();
                onSelectRelationship(rel);
              }}
            >
              {relationshipLabel(rel, graph.center.id, lang)}
              {style === 'inferred' ? ` · ${t('attributionInferred')}` : ''}
              {style === 'derived' ? ` · ${t('derivedGrouping')}` : ''}
            </button>
          );
        })}

        <div className="node-slot" style={{ left: 0, top: 0 }}>
          <NodeCard
            entity={graph.center}
            lang={lang}
            center
            highlighted={highlightedEntityId === graph.center.id}
            onNavigate={onNavigate}
          />
        </div>
        {layout.placed.map((node) => (
          <div
            className="node-slot"
            key={node.entity.id}
            style={{ left: node.x, top: node.y }}
          >
            <NodeCard
              entity={node.entity}
              lang={lang}
              center={false}
              highlighted={highlightedEntityId === node.entity.id}
              onNavigate={onNavigate}
            />
          </div>
        ))}
      </div>

      <div className="canvas-overlay canvas-legend" aria-label={t('legend')}>
        <span>
          <span className="legend-line legend-observed" aria-hidden="true" />
          {t('legendObserved')}
        </span>
        <span>
          <span className="legend-line legend-inferred" aria-hidden="true" />
          {t('legendInferred')}
        </span>
        <span>
          <span className="legend-line legend-derived" aria-hidden="true" />
          {t('legendDerived')}
        </span>
      </div>

      {hiddenTotal > 0 ? (
        <div className="canvas-overlay canvas-hidden">
          <span>
            +{hiddenTotal} {t('hiddenNodes')}
            {graph.truncated ? ` · ${t('truncatedGraph')}` : ''}
          </span>
          {layout.hiddenCount > 0 ? (
            <button type="button" className="btn btn-small" onClick={onShowMore}>
              {t('showMore')}
            </button>
          ) : null}
        </div>
      ) : null}

      {graph.entities.length === 0 && !error ? (
        <div className="canvas-overlay canvas-empty" role="status">
          {t('emptyGraph')}
          {graph.center.kind === 'network_endpoint' ? (
            <span className="canvas-empty-detail">{t('flowsUnavailable')}</span>
          ) : null}
        </div>
      ) : null}

      {loading ? (
        <div className="canvas-overlay canvas-loading" role="status">
          {t('loadingGraph')}
        </div>
      ) : null}

      {error ? (
        <div className="canvas-overlay canvas-error" role="alert">
          <strong>{t('graphError')}</strong>
          <span dir="auto">{error}</span>
          <button type="button" className="btn btn-small" onClick={onRetry}>
            {t('retry')}
          </button>
        </div>
      ) : null}
    </div>
  );
}
