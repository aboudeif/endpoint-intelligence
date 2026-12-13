/**
 * Workspace views for ribbon sections other than Home, plus the AI Insights
 * panel (mockup 02 bottom-right). All data comes from service payloads;
 * empty payloads render honest empty states — never fabricated rows.
 */
import { useMemo, useState } from 'react';
import { MAX_TABLE_ROWS } from '../constants';
import {
  formatBytes,
  formatPercent,
  formatRate,
  formatTimeOfDay,
  stringValue,
} from '../format';
import type { MessageKey } from '../i18n';
import { COLORS, RISK, riskLevel } from '../theme';
import type {
  AiStatusPayload,
  ConnectionRecord,
  EventEnvelope,
  LooseRecord,
  PoliciesPayload,
  ProcessInstance,
  ResourcePoint,
} from '../types';
import { Sparkline } from './Sparkline';

type T = (key: MessageKey) => string;

/* ---------------- generic tables ---------------- */

export function LooseTable({ rows, t }: { rows: LooseRecord[]; t: T }) {
  const columns = useMemo(() => {
    const keys: string[] = [];
    for (const row of rows.slice(0, MAX_TABLE_ROWS)) {
      for (const key of Object.keys(row)) {
        if (!keys.includes(key) && keys.length < 8) keys.push(key);
      }
    }
    return keys;
  }, [rows]);
  if (rows.length === 0) return <div className="empty-state">{t('noData')}</div>;
  return (
    <div className="table-scroll">
      <table className="data-table">
        <thead>
          <tr>{columns.map((c) => <th key={c}>{c}</th>)}</tr>
        </thead>
        <tbody>
          {rows.slice(0, MAX_TABLE_ROWS).map((row, i) => (
            <tr key={i}>
              {columns.map((c) => (
                <td key={c} title={stringValue(row[c])}>{stringValue(row[c])}</td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      {rows.length > MAX_TABLE_ROWS && <div className="muted">{t('truncatedRows')}</div>}
    </div>
  );
}

export function ProcessTable({
  processes,
  selectedId,
  onSelect,
  t,
}: {
  processes: ProcessInstance[];
  selectedId: string | null;
  onSelect: (id: string) => void;
  t: T;
}) {
  if (processes.length === 0) return <div className="empty-state">{t('noData')}</div>;
  return (
    <div className="table-scroll">
      <table className="data-table">
        <thead>
          <tr>
            <th>{t('colName')}</th>
            <th>{t('pid')}</th>
            <th>{t('propStatus')}</th>
            <th>{t('cpu')}</th>
            <th>{t('memory')}</th>
            <th>{t('diskIo')}</th>
            <th>{t('networkIo')}</th>
            <th>{t('propUser')}</th>
          </tr>
        </thead>
        <tbody>
          {processes.slice(0, MAX_TABLE_ROWS).map((p) => (
            <tr
              key={p.instance_id}
              className={p.instance_id === selectedId ? 'selected-row clickable' : 'clickable'}
              onClick={() => onSelect(p.instance_id)}
            >
              <td title={p.path ?? p.name}>{p.name}</td>
              <td>{p.pid}</td>
              <td>{p.status}</td>
              <td>{formatPercent(p.cpu_percent)}</td>
              <td>{formatBytes(p.memory_bytes)}</td>
              <td>{formatRate(p.disk_read_bps + p.disk_write_bps)}</td>
              <td>↑{formatRate(p.net_tx_bps)} ↓{formatRate(p.net_rx_bps)}</td>
              <td>{p.user ?? '—'}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {processes.length > MAX_TABLE_ROWS && <div className="muted">{t('truncatedRows')}</div>}
    </div>
  );
}

export function ConnectionTable({ connections, t }: { connections: ConnectionRecord[]; t: T }) {
  if (connections.length === 0) return <div className="empty-state">{t('noData')}</div>;
  return (
    <div className="table-scroll">
      <table className="data-table">
        <thead>
          <tr>
            <th>{t('pid')}</th>
            <th>{t('colProtocol')}</th>
            <th>{t('colLocal')}</th>
            <th>{t('colRemote')}</th>
            <th>{t('colState')}</th>
            <th>{t('colSent')}</th>
            <th>{t('colReceived')}</th>
          </tr>
        </thead>
        <tbody>
          {connections.slice(0, MAX_TABLE_ROWS).map((c) => (
            <tr key={c.id}>
              <td>{c.pid ?? '—'}</td>
              <td>{c.protocol}</td>
              <td>{c.local_addr}:{c.local_port}</td>
              <td>{c.remote_addr}:{c.remote_port}</td>
              <td>{c.state}</td>
              <td>{formatBytes(c.bytes_sent)}</td>
              <td>{formatBytes(c.bytes_received)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {connections.length > MAX_TABLE_ROWS && <div className="muted">{t('truncatedRows')}</div>}
    </div>
  );
}

export function ResourcesView({ series, t }: { series: ResourcePoint[]; t: T }) {
  if (series.length === 0) return <div className="empty-state">{t('noData')}</div>;
  const last = series[series.length - 1];
  const rows: { label: MessageKey; value: string; values: number[]; color: string }[] = [
    { label: 'cardCpu', value: formatPercent(last.cpu), values: series.map((s) => s.cpu), color: COLORS.sparkCpu },
    { label: 'cardMemory', value: formatBytes(last.memory), values: series.map((s) => s.memory), color: COLORS.sparkMemory },
    { label: 'cardDisk', value: formatRate(last.disk), values: series.map((s) => s.disk), color: COLORS.sparkDisk },
    { label: 'cardNetwork', value: formatRate(last.network), values: series.map((s) => s.network), color: COLORS.sparkNetwork },
  ];
  return (
    <div className="view-panel">
      <h2>{t('resourcesSeries')}</h2>
      {rows.map((row) => (
        <div className="resource-row" key={row.label}>
          <span className="resource-label">{t(row.label)}</span>
          <span className="resource-value">{row.value}</span>
          <Sparkline values={row.values} color={row.color} width={420} height={56} />
          <span className="muted">{formatTimeOfDay(last.t)}</span>
        </div>
      ))}
    </div>
  );
}

/* ---------------- AI ---------------- */

export function AiInsightsPanel({
  ai,
  processName,
  onInvestigate,
  onGeneratePrompt,
  onAskAi,
  t,
}: {
  ai: AiStatusPayload | null;
  processName: string | null;
  onInvestigate: () => void;
  onGeneratePrompt: () => void;
  onAskAi: () => void;
  t: T;
}) {
  const insights = ai?.insights ?? null;
  const level = insights ? riskLevel(insights.risk_score) : null;
  const levelLabel: MessageKey =
    level === 'high' ? 'riskHigh' : level === 'medium' ? 'riskMedium' : 'riskLow';
  const circumference = 2 * Math.PI * 34;
  const filled = insights ? (Math.min(insights.risk_score, RISK.max) / RISK.max) * circumference : 0;

  return (
    <section className="ai-panel">
      <h2>✦ {t('aiInsights')}</h2>
      {insights ? (
        <div className="ai-insights-body">
          <div className="risk-gauge">
            <div className="muted">{t('riskScore')}</div>
            <svg width="84" height="84" viewBox="0 0 84 84" aria-hidden="true">
              <circle cx="42" cy="42" r="34" className="gauge-track" />
              <circle
                cx="42"
                cy="42"
                r="34"
                className={`gauge-fill gauge-${level}`}
                strokeDasharray={`${filled} ${circumference}`}
                transform="rotate(-90 42 42)"
              />
            </svg>
            <div className="risk-number">
              {Math.round(insights.risk_score)} <span className="muted">/ {RISK.max}</span>
            </div>
            <span className={`badge badge-risk-${level}`}>{t(levelLabel)}</span>
          </div>
          <div className="behavior-box">
            <div className="behavior-title">
              {t('behaviorAnalysis')}{processName ? ` — ${processName}` : ''}
            </div>
            <p>{insights.summary}</p>
            <ul>
              {insights.findings.map((finding, i) => (
                <li key={i}>{finding}</li>
              ))}
            </ul>
          </div>
        </div>
      ) : (
        <div className="empty-state">{t('aiNoInsights')}</div>
      )}
      <div className="ai-actions">
        <button type="button" className="btn" onClick={onInvestigate}>⌕ {t('toolInvestigate')}</button>
        <button type="button" className="btn" onClick={onGeneratePrompt}>✦ {t('toolGeneratePrompt')}</button>
        <button type="button" className="btn btn-primary" onClick={onAskAi}>✧ {t('toolAskAi')}</button>
      </div>
    </section>
  );
}

export interface AiViewProps {
  ai: AiStatusPayload | null;
  prompt: string;
  cloudConsent: boolean;
  onCloudConsent: (enabled: boolean) => void;
  onCopyPrompt: () => void;
  onDownloadPrompt: () => void;
  onAsk: (question: string) => Promise<string | null>;
  t: T;
}

export function AiView(props: AiViewProps) {
  const { ai, prompt, cloudConsent, onCloudConsent, onCopyPrompt, onDownloadPrompt, onAsk, t } = props;
  const [question, setQuestion] = useState('');
  const [answer, setAnswer] = useState<string | null>(null);
  const [askFailed, setAskFailed] = useState(false);
  const [asking, setAsking] = useState(false);

  return (
    <div className="view-panel">
      <div className="ai-status-grid">
        <div className="metric-card">
          <div className="metric-label">{t('aiLocal')}</div>
          <div className="metric-value small">
            {ai?.local.available ? t('aiAvailable') : t('aiUnavailable')}
          </div>
          <div className="muted">{t('aiEndpoint')}: {ai?.local.endpoint ?? '—'}</div>
          <div className="muted">{t('aiModel')}: {ai?.local.model ?? '—'}</div>
        </div>
        <div className="metric-card">
          <div className="metric-label">{t('aiCloud')}</div>
          <div className="metric-value small">
            {ai?.cloud.available ? t('aiAvailable') : t('aiUnavailable')}
          </div>
          <label className="consent-row">
            <input
              type="checkbox"
              checked={cloudConsent}
              onChange={(e) => onCloudConsent(e.target.checked)}
            />
            {t('cloudConsent')}
          </label>
          <p className="muted small">{t('cloudConsentWarning')}</p>
        </div>
      </div>

      <h3>{t('promptTitle')}</h3>
      <p className="muted">{t('promptHint')}</p>
      <textarea className="prompt-text" readOnly value={prompt} rows={14} dir="ltr" />
      <div className="row-actions">
        <button type="button" className="btn" onClick={onCopyPrompt}>{t('toolCopy')}</button>
        <button type="button" className="btn" onClick={onDownloadPrompt}>{t('toolDownload')}</button>
      </div>

      <h3>{t('toolAskAi')}</h3>
      <div className="ask-row">
        <input
          type="text"
          value={question}
          placeholder={t('askPlaceholder')}
          onChange={(e) => setQuestion(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') (e.target as HTMLInputElement).form?.requestSubmit();
          }}
        />
        <button
          type="button"
          className="btn btn-primary"
          disabled={asking || !question.trim()}
          onClick={async () => {
            setAsking(true);
            setAskFailed(false);
            const result = await onAsk(question.trim());
            setAsking(false);
            if (result == null) setAskFailed(true);
            else setAnswer(result);
          }}
        >
          {asking ? t('loading') : t('askSend')}
        </button>
      </div>
      {askFailed && <div className="banner banner-warning">{t('askUnavailable')}</div>}
      {answer && (
        <div className="answer-box">
          <div className="muted">{t('aiAnswer')}</div>
          <p>{answer}</p>
        </div>
      )}
    </div>
  );
}

/* ---------------- Investigation ---------------- */

export function InvestigationView({
  detections,
  investigations,
  evidence,
  canCreate,
  onCreate,
  t,
}: {
  detections: LooseRecord[];
  investigations: LooseRecord[];
  evidence: EventEnvelope[];
  canCreate: boolean;
  onCreate: () => void;
  t: T;
}) {
  return (
    <div className="view-panel">
      <div className="row-actions">
        <button type="button" className="btn btn-primary" disabled={!canCreate} onClick={onCreate}>
          {t('toolCreateInvestigation')}
        </button>
        {!canCreate && <span className="muted">{t('needSelection')}</span>}
      </div>
      <h3>{t('detections')}</h3>
      {detections.length === 0 ? <div className="empty-state">{t('noDetections')}</div> : <LooseTable rows={detections} t={t} />}
      <h3>{t('investigations')}</h3>
      {investigations.length === 0 ? (
        <div className="empty-state">{t('noInvestigations')}</div>
      ) : (
        <LooseTable rows={investigations} t={t} />
      )}
      <h3>{t('evidence')}</h3>
      {evidence.length === 0 ? (
        <div className="empty-state">{t('noData')}</div>
      ) : (
        <ul className="plain-list">
          {evidence.slice(0, MAX_TABLE_ROWS).map((e) => (
            <li key={e.event_id}>
              {formatTimeOfDay(e.occurred_at)} — {e.event_type} [{e.event_id}]
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/* ---------------- Control ---------------- */

export interface PolicyDraft {
  name: string;
  action: string;
  target: string;
}

export function ControlView({
  policies,
  onCreatePolicy,
  onApplyPolicy,
  t,
}: {
  policies: PoliciesPayload | null;
  onCreatePolicy: (draft: PolicyDraft) => void;
  onApplyPolicy: (policy: LooseRecord) => void;
  t: T;
}) {
  const [draft, setDraft] = useState<PolicyDraft>({ name: '', action: 'block', target: '' });
  const enabled = policies?.control_enabled ?? false;
  const rows = policies?.policies ?? [];

  return (
    <div className="view-panel">
      <div className={enabled ? 'banner banner-ok' : 'banner banner-warning'}>
        {enabled ? t('controlEnabled') : t('controlGate')}
      </div>

      <h3>{t('toolCreatePolicy')}</h3>
      <div className="policy-form">
        <label>
          {t('policyName')}
          <input
            type="text"
            value={draft.name}
            onChange={(e) => setDraft({ ...draft, name: e.target.value })}
          />
        </label>
        <label>
          {t('policyAction')}
          <select value={draft.action} onChange={(e) => setDraft({ ...draft, action: e.target.value })}>
            <option value="block">{t('policyBlock')}</option>
            <option value="allow">{t('policyAllow')}</option>
            <option value="terminate">{t('policyTerminate')}</option>
          </select>
        </label>
        <label>
          {t('policyTarget')}
          <input
            type="text"
            value={draft.target}
            onChange={(e) => setDraft({ ...draft, target: e.target.value })}
          />
        </label>
        <button
          type="button"
          className="btn btn-primary"
          disabled={!enabled || !draft.name.trim() || !draft.target.trim()}
          onClick={() => onCreatePolicy(draft)}
        >
          {t('toolCreatePolicy')}
        </button>
      </div>

      <h3>{t('policies')}</h3>
      {rows.length === 0 ? (
        <div className="empty-state">{t('noPolicies')}</div>
      ) : (
        <div className="table-scroll">
          <table className="data-table">
            <thead>
              <tr>
                <th>{t('colName')}</th>
                <th>{t('colAction')}</th>
                <th>{t('colDetails')}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {rows.slice(0, MAX_TABLE_ROWS).map((policy, i) => (
                <tr key={stringValue(policy.id ?? i)}>
                  <td>{stringValue(policy.name ?? policy.id)}</td>
                  <td>{stringValue(policy.action)}</td>
                  <td title={stringValue(policy.target ?? policy.match)}>{stringValue(policy.target ?? policy.match)}</td>
                  <td>
                    <button
                      type="button"
                      className="btn btn-small"
                      disabled={!enabled}
                      onClick={() => onApplyPolicy(policy)}
                    >
                      {t('toolApplyPolicy')}
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}
