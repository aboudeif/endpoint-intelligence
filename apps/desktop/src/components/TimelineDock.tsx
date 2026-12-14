/**
 * Bottom timeline dock (mockup 02): tabs filtering event types, playback
 * cursor over the event time range, time axis, events table.
 */
import { useEffect, useMemo, useRef, useState } from 'react';
import { MAX_TABLE_ROWS, PLAYBACK_STEP_MS, PLAYBACK_TICK_MS } from '../constants';
import { formatTimeOfDay } from '../format';
import type { MessageKey } from '../i18n';
import { eventSummary, filterEvents, TIMELINE_TABS, type TimelineTab } from '../timeline';
import type { EventEnvelope, ProcessInstance } from '../types';

const TAB_LABELS: Record<TimelineTab, MessageKey> = {
  timeline: 'timelineTab',
  events: 'eventsTab',
  connections: 'connectionsTab',
  files: 'fileActivityTab',
  dns: 'dnsTab',
  packets: 'packetsTab',
};
const AXIS_TICKS = 7;

interface TimelineDockProps {
  events: EventEnvelope[];
  processes: ProcessInstance[];
  onSelectProcess: (instanceId: string) => void;
  t: (key: MessageKey) => string;
}

export function TimelineDock({ events, processes, onSelectProcess, t }: TimelineDockProps) {
  const [tab, setTab] = useState<TimelineTab>('timeline');
  const [playing, setPlaying] = useState(false);
  const [cursorMs, setCursorMs] = useState<number | null>(null);
  const timer = useRef<number | null>(null);

  const filtered = useMemo(() => filterEvents(events, tab), [events, tab]);
  const times = useMemo(
    () => filtered.map((e) => new Date(e.occurred_at).getTime()).filter((n) => !Number.isNaN(n)),
    [filtered],
  );
  const minMs = times.reduce((min, value) => Math.min(min, value), times[0] ?? 0);
  const maxMs = times.reduce((max, value) => Math.max(max, value), times[0] ?? 0);

  useEffect(() => {
    if (!playing) return;
    timer.current = window.setInterval(() => {
      setCursorMs((prev) => {
        const next = (prev ?? minMs) + PLAYBACK_STEP_MS;
        if (next >= maxMs) {
          setPlaying(false);
          return maxMs;
        }
        return next;
      });
    }, PLAYBACK_TICK_MS);
    return () => {
      if (timer.current) window.clearInterval(timer.current);
    };
  }, [playing, minMs, maxMs]);

  const visible = cursorMs == null
    ? filtered
    : filtered.filter((e) => new Date(e.occurred_at).getTime() <= cursorMs);
  const nameById = new Map(processes.map((p) => [p.instance_id, `${p.name} (${t('pid')} ${p.pid})`]));

  const ticks = Array.from({ length: AXIS_TICKS }, (_, i) =>
    times.length ? minMs + ((maxMs - minMs) * i) / (AXIS_TICKS - 1) : 0,
  );

  return (
    <section className="timeline-dock">
      <div className="timeline-tabs" role="tablist">
        {TIMELINE_TABS.map((id) => (
          <button
            key={id}
            type="button"
            role="tab"
            aria-selected={tab === id}
            className={tab === id ? 'timeline-tab active' : 'timeline-tab'}
            onClick={() => setTab(id)}
          >
            {t(TAB_LABELS[id])}
          </button>
        ))}
      </div>

      <div className="timeline-controls">
        <button
          type="button"
          className="play-button"
          aria-label={playing ? t('pause') : t('play')}
          disabled={times.length === 0}
          onClick={() => {
            if (!playing && (cursorMs == null || cursorMs >= maxMs)) setCursorMs(minMs);
            setPlaying(!playing);
          }}
        >
          {playing ? '❚❚' : '▶'}
        </button>
        <input
          type="range"
          aria-label={t('playbackCursor')}
          min={minMs}
          max={Math.max(maxMs, minMs + 1)}
          value={cursorMs ?? maxMs}
          disabled={times.length === 0}
          onChange={(e) => setCursorMs(Number(e.target.value))}
        />
        <span className="muted">
          {cursorMs != null ? formatTimeOfDay(new Date(cursorMs).toISOString()) : t('live')}
        </span>
        {cursorMs != null && (
          <button type="button" className="link-button" onClick={() => { setCursorMs(null); setPlaying(false); }}>
            {t('toolLiveView')}
          </button>
        )}
      </div>

      {times.length > 0 && (
        <div className="time-axis" dir="ltr" aria-hidden="true">
          {ticks.map((ms, i) => (
            <span key={i}>{formatTimeOfDay(new Date(ms).toISOString()).slice(0, 5)}</span>
          ))}
        </div>
      )}

      <div className="timeline-table-wrap">
        {visible.length === 0 ? (
          <div className="empty-state">{t('noData')}</div>
        ) : (
          <table className="data-table">
            <thead>
              <tr>
                <th>{t('colTime')}</th>
                <th>{t('colEvent')}</th>
                <th>{t('colEntity')}</th>
                <th>{t('colDetails')}</th>
              </tr>
            </thead>
            <tbody>
              {visible.slice(0, MAX_TABLE_ROWS).map((event) => (
                <tr
                  key={event.event_id}
                  className={event.process_instance_id ? 'clickable' : ''}
                  onClick={() => event.process_instance_id && onSelectProcess(event.process_instance_id)}
                >
                  <td>{formatTimeOfDay(event.occurred_at)}</td>
                  <td>{event.event_type}</td>
                  <td>
                    {event.process_instance_id
                      ? (nameById.get(event.process_instance_id) ?? event.entity_id ?? '—')
                      : (event.entity_id ?? '—')}
                  </td>
                  <td title={eventSummary(event)}>{eventSummary(event)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        {visible.length > MAX_TABLE_ROWS && <div className="muted">{t('truncatedRows')}</div>}
      </div>
    </section>
  );
}
