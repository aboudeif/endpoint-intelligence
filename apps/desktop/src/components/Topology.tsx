/**
 * Topology canvas (mockup 02 center): hierarchical process nodes with
 * parent→child solid edges, dashed links to side entity cards
 * (Network/Files/Registry/Services left, CPU/Memory/Disk/GPU right).
 */
import { memo, useMemo } from 'react';
import { avatarHue, formatBytes, formatPercent, formatRate, initials } from '../format';
import type { MessageKey } from '../i18n';
import {
  MAX_TOPOLOGY_DEPTH,
  MAX_TOPOLOGY_LEAVES,
  MAX_TOPOLOGY_NODES,
} from '../constants';
import { layoutTopology } from '../layout';
import { COLORS, LAYOUT } from '../theme';
import type { ProcessInstance } from '../types';
import { Sparkline } from './Sparkline';

export interface EntityFilters {
  processes: boolean;
  network: boolean;
  files: boolean;
  services: boolean;
  resources: boolean;
}

export interface SideCardData {
  networkCount: number;
  networkRxBps: number;
  networkTxBps: number;
  fileCount: number;
  registryCount: number;
  serviceCount: number;
  cpuPercent: number | null;
  memoryLabel: string;
  diskBps: number | null;
}

interface TopologyProps {
  processes: ProcessInstance[];
  selectedId: string | null;
  onSelect: (instanceId: string) => void;
  collapsed: ReadonlySet<string>;
  onToggleCollapse: (instanceId: string) => void;
  zoom: number;
  history: ReadonlyMap<string, number[]>;
  historyVersion: number;
  filters: EntityFilters;
  side: SideCardData;
  cpuHistory: number[];
  memoryHistory: number[];
  diskHistory: number[];
  t: (key: MessageKey) => string;
}

const SIDE_GUTTER = LAYOUT.sideCardWidth + 72;

function statusClass(status: string): string {
  const s = String(status ?? '').toLowerCase();
  if (s.includes('run')) return 'dot dot-running';
  if (s.includes('suspend')) return 'dot dot-suspended';
  if (s.includes('exit')) return 'dot dot-exited';
  return 'dot dot-unknown';
}

export const Topology = memo(function Topology(props: TopologyProps) {
  const { processes, selectedId, onSelect, collapsed, onToggleCollapse, zoom, history, filters, side, t } = props;
  const layout = useMemo(
    () =>
      layoutTopology(processes, collapsed, {
        maxVisibleNodes: MAX_TOPOLOGY_NODES,
        maxLeafNodes: MAX_TOPOLOGY_LEAVES,
        maxDepth: MAX_TOPOLOGY_DEPTH,
        focusId: selectedId,
      }),
    [processes, collapsed, selectedId],
  );
  const byId = useMemo(() => new Map(processes.map((p) => [p.instance_id, p])), [processes]);
  const childIds = useMemo(() => {
    const set = new Set<string>();
    for (const p of processes) if (p.parent_instance_id) set.add(p.parent_instance_id);
    return set;
  }, [processes]);

  if (!filters.processes || processes.length === 0) {
    return <div className="empty-state">{t('noData')}</div>;
  }

  const innerWidth = layout.width + SIDE_GUTTER * 2;
  const innerHeight = Math.max(layout.height, (LAYOUT.sideCardHeight + LAYOUT.sideCardGap) * 4);
  const selectedPos = selectedId ? layout.positions.get(selectedId) : undefined;

  const leftCards = [
    filters.network && {
      key: 'network',
      icon: '◎',
      title: t('cardNetwork'),
      line1: `${side.networkCount} ${t('connectionsCount')}`,
      line2: `↑ ${formatRate(side.networkTxBps)}  ↓ ${formatRate(side.networkRxBps)}`,
    },
    filters.files && {
      key: 'files',
      icon: '▣',
      title: t('cardFiles'),
      line1: `${side.fileCount} ${t('activeIo')}`,
      line2: '',
    },
    filters.files && {
      key: 'registry',
      icon: '⬡',
      title: t('cardRegistry'),
      line1: `${side.registryCount} ${t('changesCount')}`,
      line2: '',
    },
    filters.services && {
      key: 'services',
      icon: '⚙',
      title: t('cardServices'),
      line1: `${side.serviceCount} ${t('relatedCount')}`,
      line2: '',
    },
  ].filter(Boolean) as { key: string; icon: string; title: string; line1: string; line2: string }[];

  const rightCards = filters.resources
    ? [
        { key: 'cpu', icon: '▦', title: t('cardCpu'), line1: formatPercent(side.cpuPercent), values: props.cpuHistory, color: COLORS.sparkCpu },
        { key: 'memory', icon: '▤', title: t('cardMemory'), line1: side.memoryLabel, values: props.memoryHistory, color: COLORS.sparkMemory },
        { key: 'disk', icon: '▭', title: t('cardDisk'), line1: formatRate(side.diskBps), values: props.diskHistory, color: COLORS.sparkDisk },
        // GPU utilization is not part of the service payload; show honestly.
        { key: 'gpu', icon: '▧', title: t('cardGpu'), line1: t('notCollected'), values: [] as number[], color: COLORS.sparkNetwork },
      ]
    : [];

  const cardY = (index: number) => index * (LAYOUT.sideCardHeight + LAYOUT.sideCardGap) + 8;

  return (
    <>
      {layout.hiddenCount > 0 && (
        <div className="topology-summary" role="status">
          {t('topologyShowing')} {layout.visibleIds.length} {t('topologyOfProcesses')}{' '}
          {layout.totalCount} {t('topologyProcesses')}. {t('topologyHiddenHint')}
        </div>
      )}
    <div className="canvas-scroll" dir="ltr">
      <div
        className="canvas-inner"
        style={{ width: innerWidth * zoom, height: innerHeight * zoom }}
      >
        <div
          className="canvas-scale"
          style={{ width: innerWidth, height: innerHeight, transform: `scale(${zoom})` }}
        >
          <svg className="canvas-edges" width={innerWidth} height={innerHeight} aria-hidden="true">
            {layout.edges.map((edge) => {
              const from = layout.positions.get(edge.fromId);
              const to = layout.positions.get(edge.toId);
              if (!from || !to) return null;
              const x1 = SIDE_GUTTER + from.x + LAYOUT.nodeWidth / 2;
              const y1 = from.y + LAYOUT.nodeHeight;
              const x2 = SIDE_GUTTER + to.x + LAYOUT.nodeWidth / 2;
              const y2 = to.y;
              const midY = (y1 + y2) / 2;
              return (
                <path
                  key={`${edge.fromId}-${edge.toId}`}
                  d={`M ${x1} ${y1} C ${x1} ${midY}, ${x2} ${midY}, ${x2} ${y2}`}
                  className="edge-solid"
                />
              );
            })}
            {selectedPos &&
              leftCards.map((card, i) => (
                <path
                  key={`dash-l-${card.key}`}
                  d={`M ${LAYOUT.sideCardWidth} ${cardY(i) + LAYOUT.sideCardHeight / 2} C ${SIDE_GUTTER - 24} ${cardY(i) + LAYOUT.sideCardHeight / 2}, ${SIDE_GUTTER + selectedPos.x - 24} ${selectedPos.y + LAYOUT.nodeHeight / 2}, ${SIDE_GUTTER + selectedPos.x} ${selectedPos.y + LAYOUT.nodeHeight / 2}`}
                  className="edge-dashed"
                />
              ))}
            {selectedPos &&
              rightCards.map((card, i) => {
                const cardX = SIDE_GUTTER + layout.width + 72;
                return (
                  <path
                    key={`dash-r-${card.key}`}
                    d={`M ${SIDE_GUTTER + selectedPos.x + LAYOUT.nodeWidth} ${selectedPos.y + LAYOUT.nodeHeight / 2} C ${SIDE_GUTTER + selectedPos.x + LAYOUT.nodeWidth + 24} ${selectedPos.y + LAYOUT.nodeHeight / 2}, ${cardX - 24} ${cardY(i) + LAYOUT.sideCardHeight / 2}, ${cardX} ${cardY(i) + LAYOUT.sideCardHeight / 2}`}
                    className="edge-dashed"
                  />
                );
              })}
          </svg>

          {leftCards.map((card, i) => (
            <div
              key={card.key}
              className="side-card"
              style={{ left: 0, top: cardY(i), width: LAYOUT.sideCardWidth, height: LAYOUT.sideCardHeight }}
            >
              <span className="side-card-icon" aria-hidden="true">{card.icon}</span>
              <div>
                <div className="side-card-title">{card.title}</div>
                <div className="side-card-line">{card.line1}</div>
                {card.line2 && <div className="side-card-line muted">{card.line2}</div>}
              </div>
            </div>
          ))}
          {rightCards.map((card, i) => (
            <div
              key={card.key}
              className="side-card"
              style={{
                left: SIDE_GUTTER + layout.width + 72,
                top: cardY(i),
                width: LAYOUT.sideCardWidth,
                height: LAYOUT.sideCardHeight,
              }}
            >
              <span className="side-card-icon" aria-hidden="true">{card.icon}</span>
              <div>
                <div className="side-card-title">{card.title}</div>
                <div className="side-card-line">{card.line1}</div>
              </div>
              <Sparkline values={card.values} color={card.color} />
            </div>
          ))}

          {layout.visibleIds.map((id) => {
            const proc = byId.get(id);
            const pos = layout.positions.get(id);
            if (!proc || !pos) return null;
            const hidden = layout.hiddenDescendantCounts.get(id) ?? 0;
            return (
              <button
                key={id}
                type="button"
                className={id === selectedId ? 'node-card selected' : 'node-card'}
                style={{
                  left: SIDE_GUTTER + pos.x,
                  top: pos.y,
                  width: LAYOUT.nodeWidth,
                  height: LAYOUT.nodeHeight,
                }}
                onClick={() => onSelect(id)}
              >
                <span
                  className="node-avatar"
                  style={{ background: `hsl(${avatarHue(proc.name)} 65% 88%)`, color: `hsl(${avatarHue(proc.name)} 60% 32%)` }}
                  aria-hidden="true"
                >
                  {initials(proc.name)}
                </span>
                <span className="node-main">
                  <span className="node-name" title={proc.name}>{proc.name}</span>
                  <span className="node-pid">
                    <span className={statusClass(proc.status)} /> {t('pid')}: {proc.pid}
                  </span>
                  <span className="node-metrics">
                    <span>{t('cpu')} {formatPercent(proc.cpu_percent)}</span>
                    <span>{t('ram')} {formatBytes(proc.memory_bytes)}</span>
                    <span>{t('cardDisk')} {formatRate(proc.disk_read_bps + proc.disk_write_bps)}</span>
                    <span>↑{formatRate(proc.net_tx_bps)} ↓{formatRate(proc.net_rx_bps)}</span>
                  </span>
                </span>
                <span className="node-spark">
                  <Sparkline values={history.get(id) ?? []} color={COLORS.sparkCpu} width={44} height={16} />
                </span>
                {(childIds.has(id) || hidden > 0) && (
                  <span
                    className="node-toggle"
                    role="button"
                    aria-label={hidden > 0 ? t('toolExpand') : t('toolCollapse')}
                    onClick={(e) => {
                      e.stopPropagation();
                      // Budget-hidden branches expand by focusing the
                      // parent; user-collapsed branches expand directly.
                      if (hidden > 0 && !collapsed.has(id)) onSelect(id);
                      else onToggleCollapse(id);
                    }}
                  >
                    {hidden > 0 ? `+${hidden}` : '−'}
                  </span>
                )}
              </button>
            );
          })}
        </div>
      </div>
    </div>
    </>
  );
});
