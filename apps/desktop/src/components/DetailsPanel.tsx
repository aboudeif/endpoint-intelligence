/**
 * Right details panel (mockup 02): process header, tabs
 * Overview/Resources/Network/Files/Modules/Threads, metric cards with
 * sparklines, property rows. Modules/Threads show an honest not-collected
 * state when the process_details payload does not carry them.
 */
import { useState } from 'react';
import { MAX_TABLE_ROWS } from '../constants';
import {
  avatarHue,
  formatBytes,
  formatDateTime,
  formatPercent,
  formatRate,
  initials,
  stringValue,
} from '../format';
import type { MessageKey } from '../i18n';
import { COLORS } from '../theme';
import type {
  ConnectionRecord,
  LooseRecord,
  ProcessDetailsPayload,
  ProcessInstance,
} from '../types';
import { Sparkline } from './Sparkline';

type DetailTab = 'overview' | 'resources' | 'network' | 'files' | 'modules' | 'threads';

const TABS: { id: DetailTab; label: MessageKey }[] = [
  { id: 'overview', label: 'detailsOverview' },
  { id: 'resources', label: 'detailsResources' },
  { id: 'network', label: 'detailsNetwork' },
  { id: 'files', label: 'detailsFiles' },
  { id: 'modules', label: 'detailsModules' },
  { id: 'threads', label: 'detailsThreads' },
];

interface DetailsPanelProps {
  process: ProcessInstance | null;
  details: ProcessDetailsPayload | null;
  connections: ConnectionRecord[];
  fileActivities: LooseRecord[];
  cpuHistory: number[];
  t: (key: MessageKey) => string;
}

export function DetailsPanel({ process: proc, details, connections, fileActivities, cpuHistory, t }: DetailsPanelProps) {
  const [tab, setTab] = useState<DetailTab>('overview');

  if (!proc) {
    return (
      <aside className="details-panel">
        <div className="empty-state">{t('selectProcess')}</div>
      </aside>
    );
  }

  const ownConnections = connections.filter(
    (c) => c.process_instance_id === proc.instance_id || c.pid === proc.pid,
  );
  const ownFiles = fileActivities.filter(
    (f) => f.process_instance_id === proc.instance_id || f.pid === proc.pid,
  );
  const running = proc.status.toLowerCase().includes('run');

  const properties: [MessageKey, string][] = [
    ['propPath', proc.path ?? '—'],
    ['propCommand', proc.command_line ?? '—'],
    ['propSigner', proc.signer ?? t('unsigned')],
    ['propStarted', formatDateTime(proc.started_at)],
    ['propUser', proc.user ?? '—'],
    ['propSession', proc.session_id != null ? String(proc.session_id) : '—'],
    ['propIntegrity', proc.integrity ?? '—'],
    ['propArchitecture', proc.architecture ?? '—'],
    ['propHash', proc.image_hash ?? '—'],
    ['propParentPid', proc.parent_pid != null ? String(proc.parent_pid) : '—'],
    ['propThreads', proc.thread_count != null ? String(proc.thread_count) : '—'],
    ['propStatus', proc.status],
  ];

  return (
    <aside className="details-panel">
      <div className="details-header">
        <span
          className="details-avatar"
          style={{ background: `hsl(${avatarHue(proc.name)} 65% 88%)`, color: `hsl(${avatarHue(proc.name)} 60% 32%)` }}
          aria-hidden="true"
        >
          {initials(proc.name)}
        </span>
        <div className="details-title">
          <div className="details-name" title={proc.name}>{proc.name}</div>
          <div className="muted">
            {t('pid')}: {proc.pid}
            {proc.signer ? ` · ${proc.signer}` : ''}
          </div>
        </div>
        <span className={running ? 'badge badge-running' : 'badge'}>
          {running ? t('statusRunning') : proc.status}
        </span>
      </div>

      <div className="details-tabs" role="tablist">
        {TABS.map((item) => (
          <button
            key={item.id}
            type="button"
            role="tab"
            aria-selected={tab === item.id}
            className={tab === item.id ? 'details-tab active' : 'details-tab'}
            onClick={() => setTab(item.id)}
          >
            {t(item.label)}
          </button>
        ))}
      </div>

      {tab === 'overview' && (
        <>
          <div className="metric-cards">
            <div className="metric-card">
              <div className="metric-label">{t('cpu')}</div>
              <div className="metric-value">{formatPercent(proc.cpu_percent)}</div>
              <Sparkline values={cpuHistory} color={COLORS.sparkCpu} width={72} />
            </div>
            <div className="metric-card">
              <div className="metric-label">{t('memory')}</div>
              <div className="metric-value">{formatBytes(proc.memory_bytes)}</div>
              <Sparkline values={cpuHistory} color={COLORS.sparkMemory} width={72} />
            </div>
            <div className="metric-card">
              <div className="metric-label">{t('diskIo')}</div>
              <div className="metric-value">{formatRate(proc.disk_read_bps + proc.disk_write_bps)}</div>
              <Sparkline values={cpuHistory} color={COLORS.sparkDisk} width={72} />
            </div>
            <div className="metric-card">
              <div className="metric-label">{t('networkIo')}</div>
              <div className="metric-value small">
                ↑ {formatRate(proc.net_tx_bps)}
                <br />↓ {formatRate(proc.net_rx_bps)}
              </div>
              <Sparkline values={cpuHistory} color={COLORS.sparkNetwork} width={72} />
            </div>
          </div>
          <dl className="property-rows">
            {properties.map(([label, value]) => (
              <div className="property-row" key={label}>
                <dt>{t(label)}</dt>
                <dd title={value}>{value}</dd>
              </div>
            ))}
          </dl>
        </>
      )}

      {tab === 'resources' && (
        <div className="details-body">
          <div className="metric-cards">
            <div className="metric-card">
              <div className="metric-label">{t('cpu')}</div>
              <div className="metric-value">{formatPercent(proc.cpu_percent)}</div>
            </div>
            <div className="metric-card">
              <div className="metric-label">{t('memory')}</div>
              <div className="metric-value">{formatBytes(proc.memory_bytes)}</div>
            </div>
            <div className="metric-card">
              <div className="metric-label">{t('diskIo')}</div>
              <div className="metric-value small">
                R {formatRate(proc.disk_read_bps)}
                <br />W {formatRate(proc.disk_write_bps)}
              </div>
            </div>
            <div className="metric-card">
              <div className="metric-label">{t('networkIo')}</div>
              <div className="metric-value small">
                ↑ {formatRate(proc.net_tx_bps)}
                <br />↓ {formatRate(proc.net_rx_bps)}
              </div>
            </div>
          </div>
          <Sparkline values={cpuHistory} color={COLORS.sparkCpu} width={320} height={64} />
        </div>
      )}

      {tab === 'network' && (
        <div className="details-body">
          {ownConnections.length === 0 ? (
            <div className="empty-state">{t('noData')}</div>
          ) : (
            <table className="data-table compact">
              <thead>
                <tr>
                  <th>{t('colProtocol')}</th>
                  <th>{t('colRemote')}</th>
                  <th>{t('colState')}</th>
                </tr>
              </thead>
              <tbody>
                {ownConnections.slice(0, MAX_TABLE_ROWS).map((c) => (
                  <tr key={c.id}>
                    <td>{c.protocol}</td>
                    <td>{c.remote_addr}:{c.remote_port}</td>
                    <td>{c.state}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      )}

      {tab === 'files' && (
        <div className="details-body">
          {ownFiles.length === 0 ? (
            <div className="empty-state">{t('noData')}</div>
          ) : (
            <ul className="plain-list">
              {ownFiles.slice(0, MAX_TABLE_ROWS).map((f, i) => (
                <li key={i}>
                  {stringValue(f.action ?? f.operation)} — {stringValue(f.path ?? f.file_path)}
                </li>
              ))}
            </ul>
          )}
        </div>
      )}

      {tab === 'modules' && (
        <div className="details-body">
          {!details?.modules?.length ? (
            <div className="empty-state">{t('notCollected')}</div>
          ) : (
            <ul className="plain-list">
              {details.modules.slice(0, MAX_TABLE_ROWS).map((m, i) => (
                <li key={i}>{stringValue(m.name ?? m.path)}</li>
              ))}
            </ul>
          )}
        </div>
      )}

      {tab === 'threads' && (
        <div className="details-body">
          {!details?.threads?.length ? (
            <div className="empty-state">
              {t('notCollected')}
              {proc.thread_count != null && (
                <div>{t('propThreads')}: {proc.thread_count}</div>
              )}
            </div>
          ) : (
            <ul className="plain-list">
              {details.threads.slice(0, MAX_TABLE_ROWS).map((th, i) => (
                <li key={i}>{stringValue(th.tid ?? th.id)} — {stringValue(th.state)}</li>
              ))}
            </ul>
          )}
        </div>
      )}
    </aside>
  );
}
