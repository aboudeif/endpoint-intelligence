import type { Language } from '../constants';
import { formatEpochMs, formatEpochTime } from '../format';
import { translate } from '../i18n';
import {
  GAP_EVENT_TYPE,
  eventSummary,
  eventTargetEntityId,
  markerFraction,
  type TimelineStore,
} from '../timeline';
import type { EventEnvelope } from '../types';

export interface TimeRailProps {
  lang: Language;
  store: TimelineStore;
  /** Historical cursor epoch ms; null = live. */
  cursorMs: number | null;
  playing: boolean;
  subscribeUnavailable: boolean;
  onCursor: (ms: number | null) => void;
  onTogglePlay: () => void;
  onEventFocus: (event: EventEnvelope) => void;
  onClose: () => void;
}

const MAX_EVENT_BUTTONS = 60;

/**
 * Compact collapsible time rail (Task I): markers, cursor, playback,
 * Live/historical, gap indicators. No persistent event table;
 * selecting an event navigates to its entity graph.
 */
export function TimeRail(props: TimeRailProps) {
  const { lang, store, cursorMs, playing, subscribeUnavailable } = props;
  const t = (key: Parameters<typeof translate>[1]) => translate(lang, key);
  const first = store.events.at(0)?.occurred_at_ms;
  const last = store.events.at(-1)?.occurred_at_ms;
  const cursor = cursorMs ?? last ?? 0;
  const recent = store.events.slice(-MAX_EVENT_BUTTONS).reverse();

  return (
    <section className="time-rail" aria-label={t('timeline')}>
      <div className="time-rail-head">
        <strong>{t('timeline')}</strong>
        <span className={cursorMs == null ? 'live-badge' : 'historical-badge'}>
          {cursorMs == null ? t('live') : t('historical')}
        </span>
        {cursorMs != null ? (
          <span dir="ltr">
            {t('cursorTime')}: {formatEpochMs(cursorMs)}
          </span>
        ) : null}
        <span className="time-rail-spacer" />
        <button type="button" className="btn btn-small" onClick={props.onTogglePlay}>
          {playing ? t('pause') : t('play')}
        </button>
        {cursorMs != null ? (
          <button type="button" className="btn btn-small" onClick={() => props.onCursor(null)}>
            {t('goLive')}
          </button>
        ) : null}
        <button type="button" className="btn btn-small" onClick={props.onClose} aria-label={t('close')}>
          ×
        </button>
      </div>

      {store.events.length === 0 ? (
        <p className="time-rail-empty">{t('timelineEmpty')}</p>
      ) : (
        <>
          <div className="time-rail-track" dir="ltr">
            {store.events.map((event) => (
              <button
                key={event.event_id}
                type="button"
                className={`time-marker${event.event_type === GAP_EVENT_TYPE ? ' is-gap' : ''}`}
                style={{ left: `${markerFraction(store, event.occurred_at_ms) * 100}%` }}
                title={`${formatEpochTime(event.occurred_at_ms)} ${event.event_type}`}
                aria-label={`${event.event_type} ${formatEpochMs(event.occurred_at_ms)}`}
                onClick={() => props.onEventFocus(event)}
              />
            ))}
            <input
              type="range"
              className="time-cursor"
              aria-label={t('cursorTime')}
              min={first ?? 0}
              max={last ?? 0}
              value={cursor}
              onChange={(event) => props.onCursor(Number(event.target.value))}
            />
          </div>
          <div className="time-rail-events">
            {recent.map((event) => {
              const target = eventTargetEntityId(event);
              const summary = eventSummary(event);
              return (
                <button
                  key={event.event_id}
                  type="button"
                  className="time-event"
                  disabled={!target}
                  title={target ? t('eventFocus') : undefined}
                  onClick={() => props.onEventFocus(event)}
                >
                  <span dir="ltr">{formatEpochTime(event.occurred_at_ms)}</span>
                  <span dir="auto">{event.event_type}</span>
                  {summary ? (
                    <span className="time-event-summary" dir="auto">
                      {summary}
                    </span>
                  ) : null}
                </button>
              );
            })}
          </div>
        </>
      )}

      {store.hasGap ? (
        <p className="time-rail-note" role="status">
          {t('timelineGap')}
        </p>
      ) : null}
      {store.limitReached ? (
        <p className="time-rail-note" role="status">
          {t('timelineLimit')}
        </p>
      ) : null}
      {subscribeUnavailable ? (
        <p className="time-rail-note" role="status">
          {t('subscribeUnavailable')}
        </p>
      ) : null}
    </section>
  );
}
