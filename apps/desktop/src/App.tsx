import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { api, control } from './api';
import { AiPanel } from './components/AiPanel';
import { GraphCanvas } from './components/GraphCanvas';
import { TimeRail } from './components/TimeRail';
import {
  COLLECTION_PROFILES,
  DEFAULT_LANGUAGE,
  DEFAULT_THEME,
  DEVICE_ROOT_ID,
  LANGUAGES,
  MAX_VISIBLE_NODES,
  PLAYBACK_STEP_MS,
  PLAYBACK_TICK_MS,
  RESOURCE_SAMPLE_INTERVAL_MS,
  SEARCH_DEBOUNCE_MS,
  SEARCH_MIN_CHARS,
  STORAGE_KEYS,
  SUBSCRIBE_INTERVAL_MS,
  THEMES,
  VISIBLE_NODE_STEP,
  type CollectionProfile,
  type Language,
  type ThemeName,
} from './constants';
import {
  breadcrumbOf,
  clampZoom,
  createStack,
  emptyFilters,
  entityDisplayLabel,
  goBack,
  goToBreadcrumb,
  isRoot,
  kindLabelKey,
  makeNavState,
  navigateTo,
  resetToRoot,
  updateCurrent,
  type NavigationStack,
} from './graph';
import { directionFor, translate, type MessageKey } from './i18n';
import {
  canRefresh,
  initialRefreshBackoff,
  recordRefreshFailure,
  recordRefreshSuccess,
  type RefreshBackoffState,
} from './refreshPolicy';
import {
  emptyTimelineStore,
  eventTargetEntityId,
  ingestEvents,
  type TimelineStore,
} from './timeline';
import { LAYOUT } from './theme';
import type {
  EventEnvelope,
  GraphEntity,
  GraphFilters,
  SearchResultItem,
  StatusPayload,
} from './types';

/**
 * Unknown subscribe cursor: the service replays its most recent page,
 * which bootstraps the cursor when no timeline page is available.
 * Deduplication makes the overlap harmless.
 */
const BOOTSTRAP_CURSOR = 'bootstrap';
const MAX_SUBSCRIBE_CHAIN = 4;

function stored<T extends string>(key: string, allowed: readonly T[], fallback: T): T {
  try {
    const value = localStorage.getItem(key);
    return value && (allowed as readonly string[]).includes(value) ? (value as T) : fallback;
  } catch {
    return fallback;
  }
}

export default function App() {
  const [lang, setLang] = useState<Language>(() =>
    stored(STORAGE_KEYS.language, LANGUAGES, DEFAULT_LANGUAGE),
  );
  const [theme, setTheme] = useState<ThemeName>(() =>
    stored(STORAGE_KEYS.theme, THEMES, DEFAULT_THEME),
  );
  const [cloudConsent, setCloudConsent] = useState<boolean>(() => {
    try {
      return localStorage.getItem(STORAGE_KEYS.cloudConsent) === 'true';
    } catch {
      return false;
    }
  });
  const t = useCallback((key: MessageKey) => translate(lang, key), [lang]);

  const [stack, setStack] = useState<NavigationStack | null>(null);
  const stackRef = useRef<NavigationStack | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [status, setStatus] = useState<StatusPayload | null>(null);
  const [paused, setPaused] = useState(false);
  const [timeline, setTimeline] = useState<TimelineStore>(emptyTimelineStore);
  const timelineRef = useRef(timeline);
  const [subscribeUnavailable, setSubscribeUnavailable] = useState(false);
  const [showActivity, setShowActivity] = useState(false);
  const [showAi, setShowAi] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const [showFilters, setShowFilters] = useState(false);
  const [fitRequest, setFitRequest] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [searchText, setSearchText] = useState('');
  const [searchResults, setSearchResults] = useState<SearchResultItem[] | null>(null);
  const [pendingProfile, setPendingProfile] = useState<CollectionProfile | null>(null);
  const [settingsMessage, setSettingsMessage] = useState<string | null>(null);
  const [draftFilters, setDraftFilters] = useState<GraphFilters>(emptyFilters());

  const navInFlight = useRef(false);
  const sampleInFlight = useRef(false);
  const subscribeInFlight = useRef(false);
  const backoffRef = useRef<RefreshBackoffState>(initialRefreshBackoff());
  const pendingRetryRef = useRef<(() => void) | null>(null);
  const queuedRefreshRef = useRef<{ filters?: GraphFilters; timestamp?: number | null } | null>(
    null,
  );

  const applyStack = useCallback((next: NavigationStack | null) => {
    stackRef.current = next;
    setStack(next);
  }, []);

  useEffect(() => {
    document.documentElement.lang = lang;
    document.documentElement.dir = directionFor(lang);
    try {
      localStorage.setItem(STORAGE_KEYS.language, lang);
    } catch {
      /* preference only */
    }
  }, [lang]);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      localStorage.setItem(STORAGE_KEYS.theme, theme);
    } catch {
      /* preference only */
    }
  }, [theme]);

  useEffect(() => {
    timelineRef.current = timeline;
  }, [timeline]);

  const loadRoot = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    const [statusResult, graphResult, timelineResult] = await Promise.all([
      api.status(),
      api.graphNeighborhood(DEVICE_ROOT_ID),
      api.timeline(),
    ]);
    if (statusResult.ok) setStatus(statusResult.data);
    if (timelineResult.ok) {
      setTimeline((store) =>
        ingestEvents(store, timelineResult.data.events, {
          limitReached: timelineResult.data.limit_reached,
        }),
      );
    }
    if (graphResult.ok) {
      applyStack(createStack(makeNavState(graphResult.data)));
      setFitRequest((value) => value + 1);
      backoffRef.current = recordRefreshSuccess();
    } else {
      setLoadError(graphResult.message);
      backoffRef.current = recordRefreshFailure(backoffRef.current, Date.now());
    }
    setLoading(false);
  }, [applyStack]);

  useEffect(() => {
    void loadRoot();
  }, [loadRoot]);

  /** Fetch a neighborhood and push it as the new focused graph. */
  const navigateToId = useCallback(
    async (entityId: string, highlight: string | null = null) => {
      const current = stackRef.current;
      if (!current || navInFlight.current) return;
      if (entityId === current.current.entityId) {
        applyStack(updateCurrent(current, { highlightedEntityId: highlight ?? entityId }));
        return;
      }
      navInFlight.current = true;
      setLoading(true);
      setLoadError(null);
      const result = await api.graphNeighborhood(entityId, {
        atMs: current.current.timestamp,
      });
      navInFlight.current = false;
      setLoading(false);
      const latest = stackRef.current;
      if (!latest) return;
      if (result.ok) {
        applyStack(
          navigateTo(
            latest,
            makeNavState(result.data, {
              timestamp: latest.current.timestamp,
              highlightedEntityId: highlight,
            }),
          ),
        );
        setFitRequest((value) => value + 1);
      } else {
        setLoadError(result.message);
        pendingRetryRef.current = () => void navigateToId(entityId, highlight);
      }
    },
    [applyStack],
  );

  const onNavigateEntity = useCallback(
    (entity: GraphEntity) => void navigateToId(entity.id),
    [navigateToId],
  );

  /** Re-query the current center in place (sampling / filters / cursor). */
  const refreshCurrent = useCallback(
    async (patch: { filters?: GraphFilters; timestamp?: number | null } = {}) => {
      const current = stackRef.current;
      if (!current) return;
      if (sampleInFlight.current) {
        // Keep only the latest queued patch (slider/playback bursts).
        queuedRefreshRef.current = patch;
        return;
      }
      sampleInFlight.current = true;
      const filters = patch.filters ?? current.current.filters;
      const timestamp =
        patch.timestamp !== undefined ? patch.timestamp : current.current.timestamp;
      const result = await api.graphNeighborhood(current.current.entityId, {
        filters,
        atMs: timestamp,
      });
      sampleInFlight.current = false;
      const latest = stackRef.current;
      if (!latest || latest.current.entityId !== current.current.entityId) return;
      if (result.ok) {
        applyStack(
          updateCurrent(latest, {
            graph: result.data,
            entityLabel: result.data.center.label,
            entityKind: result.data.center.kind,
            filters,
            timestamp,
          }),
        );
        setLoadError(null);
        backoffRef.current = recordRefreshSuccess();
      } else {
        setLoadError(result.message);
        backoffRef.current = recordRefreshFailure(backoffRef.current, Date.now());
        pendingRetryRef.current = () => void refreshCurrent(patch);
      }
      const queued = queuedRefreshRef.current;
      queuedRefreshRef.current = null;
      if (queued) void refreshCurrent(queued);
    },
    [applyStack],
  );

  // Resource sampling: separately controlled interval, current bounded
  // neighborhood only — never a full endpoint re-query.
  useEffect(() => {
    if (paused) return;
    const timer = window.setInterval(() => {
      const current = stackRef.current;
      if (!current || current.current.timestamp != null) return;
      if (!canRefresh(backoffRef.current, Date.now(), false)) return;
      void refreshCurrent();
    }, RESOURCE_SAMPLE_INTERVAL_MS);
    return () => window.clearInterval(timer);
  }, [paused, refreshCurrent]);

  // IPC Subscribe cursor replay with dedup/backpressure (Task I).
  useEffect(() => {
    if (paused) return;
    let cancelled = false;
    const tick = async () => {
      if (subscribeInFlight.current) return;
      subscribeInFlight.current = true;
      try {
        for (let chain = 0; chain < MAX_SUBSCRIBE_CHAIN && !cancelled; chain += 1) {
          const cursor = timelineRef.current.cursor || BOOTSTRAP_CURSOR;
          const result = await api.subscribeEvents(cursor);
          if (cancelled) return;
          if (!result.ok) {
            setSubscribeUnavailable(true);
            return;
          }
          setSubscribeUnavailable(false);
          if (result.data.events.length) {
            setTimeline((store) => ingestEvents(store, result.data.events));
            // Let the ref catch up before chaining the next batch.
            timelineRef.current = ingestEvents(timelineRef.current, result.data.events);
          } else if (result.data.cursor && result.data.cursor !== cursor) {
            timelineRef.current = { ...timelineRef.current, cursor: result.data.cursor };
          }
          if (!result.data.more) return;
        }
      } finally {
        subscribeInFlight.current = false;
      }
    };
    const timer = window.setInterval(() => void tick(), SUBSCRIBE_INTERVAL_MS);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [paused]);

  // Timeline playback advances the historical cursor.
  useEffect(() => {
    if (!playing) return;
    const timer = window.setInterval(() => {
      const current = stackRef.current;
      const last = timelineRef.current.events.at(-1)?.occurred_at_ms;
      if (!current || last == null) {
        setPlaying(false);
        return;
      }
      const start =
        current.current.timestamp ??
        timelineRef.current.events.at(0)?.occurred_at_ms ??
        last;
      const next = start + PLAYBACK_STEP_MS;
      if (next >= last) {
        setPlaying(false);
        void refreshCurrent({ timestamp: null });
      } else {
        void refreshCurrent({ timestamp: next });
      }
    }, PLAYBACK_TICK_MS);
    return () => window.clearInterval(timer);
  }, [playing, refreshCurrent]);

  // Search navigates into the graph, never into a table.
  useEffect(() => {
    const text = searchText.trim();
    if (text.length < SEARCH_MIN_CHARS) {
      setSearchResults(null);
      return;
    }
    const timer = window.setTimeout(() => {
      void api.search(text).then((result) => {
        setSearchResults(result.ok ? result.data.results : []);
      });
    }, SEARCH_DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [searchText]);

  const current = stack?.current ?? null;
  const breadcrumbs = useMemo(() => (stack ? breadcrumbOf(stack) : []), [stack]);
  const selectedRelationship = useMemo(
    () =>
      current?.graph.relationships.find(
        (rel) => rel.id === current.selectedRelationshipId,
      ) ?? null,
    [current],
  );
  const availableEntityKinds = useMemo(
    () => [...new Set(current?.graph.entities.map((entity) => entity.kind) ?? [])].sort(),
    [current],
  );
  const availableRelationshipKinds = useMemo(
    () => [...new Set(current?.graph.relationships.map((rel) => rel.kind) ?? [])].sort(),
    [current],
  );

  const onEventFocus = useCallback(
    (event: EventEnvelope) => {
      const target = eventTargetEntityId(event);
      if (!target) return;
      void navigateToId(target, target);
    },
    [navigateToId],
  );

  const askAi = useCallback(
    async (prompt: string, cloud: boolean): Promise<string | null> => {
      if (cloud && !cloudConsent) return null;
      const result = await api.aiAsk(prompt, cloud);
      if (!result.ok) return null;
      const answer = result.data.answer;
      return typeof answer === 'string' && answer ? answer : null;
    },
    [cloudConsent],
  );

  const applyProfile = useCallback(async () => {
    if (!pendingProfile) return;
    const result = await control('set_profile', { profile: pendingProfile }, true);
    setSettingsMessage(
      result.ok
        ? t('actionDone')
        : `${t('actionFailed')}: ${result.message ?? result.error ?? ''}`,
    );
    setPendingProfile(null);
    const statusResult = await api.status();
    if (statusResult.ok) setStatus(statusResult.data);
  }, [pendingProfile, t]);

  const profileValue: CollectionProfile = (COLLECTION_PROFILES as readonly string[]).includes(
    status?.profile ?? '',
  )
    ? (status?.profile as CollectionProfile)
    : 'standard';
  const profileLabel: Record<CollectionProfile, MessageKey> = {
    standard: 'profileStandard',
    deep: 'profileDeep',
    forensic: 'profileForensic',
  };

  const toggleDraft = (group: keyof GraphFilters, value: string) => {
    setDraftFilters((draft) => {
      const list = draft[group].includes(value)
        ? draft[group].filter((item) => item !== value)
        : [...draft[group], value];
      return { ...draft, [group]: list };
    });
  };

  return (
    <div className="app-shell" dir={directionFor(lang)}>
      <header className="app-header">
        <span className="app-identity">
          <span className="app-mark" aria-hidden="true">
            ◉
          </span>
          {t('appName')}
        </span>
        {stack && !isRoot(stack) ? (
          <button
            type="button"
            className="btn btn-small"
            onClick={() => {
              applyStack(goBack(stack));
              setLoadError(null);
            }}
          >
            ← {t('back')}
          </button>
        ) : null}
        <nav className="breadcrumb" aria-label={t('topology')}>
          {breadcrumbs.map((level, index) => (
            <span key={`${level.entityId}-${index}`} className="breadcrumb-item">
              {index > 0 ? <span aria-hidden="true">›</span> : null}
              <button
                type="button"
                className={index === breadcrumbs.length - 1 ? 'is-current' : ''}
                disabled={index === breadcrumbs.length - 1}
                onClick={() => {
                  if (stack) applyStack(goToBreadcrumb(stack, index));
                  setLoadError(null);
                }}
              >
                {index === 0 && level.entityKind === 'host'
                  ? t('device')
                  : entityDisplayLabel(level.graph.center, lang)}
              </button>
            </span>
          ))}
        </nav>
        <span className="header-spacer" />
        <button
          type="button"
          className={`live-toggle${paused ? ' is-paused' : ''}`}
          aria-label={paused ? t('resumeLive') : t('pauseLive')}
          onClick={() => setPaused((value) => !value)}
        >
          <span className="live-dot" aria-hidden="true" />
          {current?.timestamp != null ? t('historical') : paused ? t('paused') : t('live')}
        </button>
        <span className="search-box">
          <input
            type="search"
            value={searchText}
            placeholder={t('searchPlaceholder')}
            aria-label={t('searchPlaceholder')}
            onChange={(event) => setSearchText(event.target.value)}
          />
          {searchResults ? (
            <span className="search-results" role="listbox" aria-label={t('searchResults')}>
              {searchResults.length === 0 ? (
                <span className="search-empty">{t('searchNoResults')}</span>
              ) : (
                searchResults.map((result) => (
                  <button
                    key={`${result.kind}-${result.entityId}-${result.detail}`}
                    type="button"
                    role="option"
                    aria-selected="false"
                    onClick={() => {
                      setSearchText('');
                      setSearchResults(null);
                      void navigateToId(result.entityId, result.entityId);
                    }}
                  >
                    <span dir="auto">{result.label}</span>
                    <small>
                      {t(kindLabelKey(result.kind))}
                      {result.detail ? ` · ${result.detail}` : ''}
                    </small>
                  </button>
                ))
              )}
            </span>
          ) : null}
        </span>
        <button
          type="button"
          className="btn btn-small"
          aria-label={t('settings')}
          onClick={() => setShowSettings((value) => !value)}
        >
          ⚙ {t('settings')}
        </button>
      </header>

      <main className="graph-main">
        {current ? (
          <GraphCanvas
            lang={lang}
            graph={current.graph}
            zoom={current.zoom}
            pan={current.pan}
            visibleLimit={current.visibleLimit}
            selectedRelationshipId={current.selectedRelationshipId}
            highlightedEntityId={current.highlightedEntityId}
            loading={loading}
            error={loadError}
            fitRequest={fitRequest}
            onNavigate={onNavigateEntity}
            onSelectRelationship={(rel) => {
              if (stackRef.current) {
                applyStack(
                  updateCurrent(stackRef.current, {
                    selectedRelationshipId: rel?.id ?? null,
                  }),
                );
              }
            }}
            onCamera={(zoom, pan) => {
              if (stackRef.current) {
                applyStack(updateCurrent(stackRef.current, { zoom, pan }));
              }
            }}
            onShowMore={() => {
              if (stackRef.current) {
                applyStack(
                  updateCurrent(stackRef.current, {
                    visibleLimit:
                      stackRef.current.current.visibleLimit + VISIBLE_NODE_STEP,
                  }),
                );
              }
            }}
            onRetry={() => {
              if (pendingRetryRef.current) pendingRetryRef.current();
              else void refreshCurrent();
            }}
          />
        ) : (
          <div className="graph-placeholder" role={loadError ? 'alert' : 'status'}>
            {loadError ? (
              <>
                <strong>{t('serviceUnavailable')}</strong>
                <p>{t('serviceUnavailableBody')}</p>
                <p dir="auto">{loadError}</p>
                <button type="button" className="btn btn-primary" onClick={() => void loadRoot()}>
                  {t('retry')}
                </button>
              </>
            ) : (
              <p>{t('loadingGraph')}</p>
            )}
          </div>
        )}

        {showFilters && current ? (
          <section className="sheet filters-sheet" aria-label={t('filters')}>
            <div className="sheet-head">
              <strong>{t('filters')}</strong>
              <span className="sheet-subtitle">{t('filtersHint')}</span>
              <span className="time-rail-spacer" />
              <button
                type="button"
                className="btn btn-small"
                aria-label={t('close')}
                onClick={() => setShowFilters(false)}
              >
                ×
              </button>
            </div>
            <h3>{t('entityKinds')}</h3>
            <div className="filter-options">
              {availableEntityKinds.map((kind) => (
                <label key={kind}>
                  <input
                    type="checkbox"
                    checked={draftFilters.entityKinds.includes(kind)}
                    onChange={() => toggleDraft('entityKinds', kind)}
                  />
                  {t(kindLabelKey(kind))}
                </label>
              ))}
            </div>
            <h3>{t('relationshipKinds')}</h3>
            <div className="filter-options">
              {availableRelationshipKinds.map((kind) => (
                <label key={kind}>
                  <input
                    type="checkbox"
                    checked={draftFilters.relationshipKinds.includes(kind)}
                    onChange={() => toggleDraft('relationshipKinds', kind)}
                  />
                  <span dir="ltr">{kind}</span>
                </label>
              ))}
            </div>
            <div className="sheet-actions">
              <button
                type="button"
                className="btn btn-small"
                onClick={() => {
                  setDraftFilters(emptyFilters());
                  void refreshCurrent({ filters: emptyFilters() });
                }}
              >
                {t('clearFilters')}
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => {
                  setShowFilters(false);
                  void refreshCurrent({ filters: draftFilters });
                }}
              >
                {t('applyFilters')}
              </button>
            </div>
          </section>
        ) : null}

        {showAi && current ? (
          <AiPanel
            lang={lang}
            graph={current.graph}
            selectedRelationship={selectedRelationship}
            events={timeline.events}
            cloudConsent={cloudConsent}
            onCloudConsent={(consent) => {
              setCloudConsent(consent);
              try {
                localStorage.setItem(STORAGE_KEYS.cloudConsent, String(consent));
              } catch {
                /* preference only */
              }
            }}
            onAsk={askAi}
            onClose={() => setShowAi(false)}
          />
        ) : null}

        {showSettings ? (
          <section className="sheet settings-sheet" aria-label={t('settings')}>
            <div className="sheet-head">
              <strong>{t('settings')}</strong>
              <span className="time-rail-spacer" />
              <button
                type="button"
                className="btn btn-small"
                aria-label={t('close')}
                onClick={() => setShowSettings(false)}
              >
                ×
              </button>
            </div>
            <label className="settings-row">
              {t('language')}
              <select
                value={lang}
                onChange={(event) => setLang(event.target.value as Language)}
              >
                {LANGUAGES.map((language) => (
                  <option key={language} value={language}>
                    {language === 'ar' ? 'العربية' : 'English'}
                  </option>
                ))}
              </select>
            </label>
            <label className="settings-row">
              {t('theme')}
              <select
                value={theme}
                onChange={(event) => setTheme(event.target.value as ThemeName)}
              >
                {THEMES.map((name) => (
                  <option key={name} value={name}>
                    {name === 'dark' ? t('themeDark') : t('themeLight')}
                  </option>
                ))}
              </select>
            </label>
            <label className="settings-row">
              {t('profile')}
              <select
                value={pendingProfile ?? profileValue}
                onChange={(event) =>
                  setPendingProfile(event.target.value as CollectionProfile)
                }
              >
                {COLLECTION_PROFILES.map((profile) => (
                  <option key={profile} value={profile}>
                    {t(profileLabel[profile])}
                  </option>
                ))}
              </select>
            </label>
            <p className="sheet-note">{t('profileHint')}</p>
            {pendingProfile && pendingProfile !== profileValue ? (
              <div className="sheet-actions">
                <span>{t('confirmProfile')}</span>
                <button
                  type="button"
                  className="btn btn-small"
                  onClick={() => setPendingProfile(null)}
                >
                  {t('cancel')}
                </button>
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={() => void applyProfile()}
                >
                  {t('confirm')}
                </button>
              </div>
            ) : null}
            {settingsMessage ? (
              <p className="sheet-note" role="status" dir="auto">
                {settingsMessage}
              </p>
            ) : null}
            <p className="sheet-note">
              {status?.control_enabled ? t('controlEnabled') : t('controlDisabled')}
            </p>
            {status?.collectors.length ? (
              <>
                <h3>{t('collectors')}</h3>
                <ul className="collector-list">
                  {status.collectors.map((collector) => (
                    <li key={collector.name}>
                      <span dir="ltr">{collector.name}</span>
                      <span>{collector.status}</span>
                    </li>
                  ))}
                </ul>
              </>
            ) : null}
          </section>
        ) : null}
      </main>

      {showActivity ? (
        <TimeRail
          lang={lang}
          store={timeline}
          cursorMs={current?.timestamp ?? null}
          playing={playing}
          subscribeUnavailable={subscribeUnavailable}
          onCursor={(ms) => void refreshCurrent({ timestamp: ms })}
          onTogglePlay={() => setPlaying((value) => !value)}
          onEventFocus={onEventFocus}
          onClose={() => setShowActivity(false)}
        />
      ) : null}

      <footer className="bottom-toolbar">
        <button
          type="button"
          className="btn btn-small"
          aria-label={t('zoomOut')}
          disabled={!current}
          onClick={() => {
            if (stackRef.current) {
              applyStack(
                updateCurrent(stackRef.current, {
                  zoom: clampZoom(stackRef.current.current.zoom - LAYOUT.zoomStep),
                }),
              );
            }
          }}
        >
          −
        </button>
        <span className="zoom-level" dir="ltr">
          {Math.round((current?.zoom ?? LAYOUT.zoomDefault) * 100)}%
        </span>
        <button
          type="button"
          className="btn btn-small"
          aria-label={t('zoomIn')}
          disabled={!current}
          onClick={() => {
            if (stackRef.current) {
              applyStack(
                updateCurrent(stackRef.current, {
                  zoom: clampZoom(stackRef.current.current.zoom + LAYOUT.zoomStep),
                }),
              );
            }
          }}
        >
          +
        </button>
        <button
          type="button"
          className="btn btn-small"
          disabled={!current}
          onClick={() => setFitRequest((value) => value + 1)}
        >
          {t('fitGraph')}
        </button>
        <button
          type="button"
          className="btn btn-small"
          disabled={!stack}
          onClick={() => {
            if (stackRef.current) {
              applyStack(
                updateCurrent(resetToRoot(stackRef.current), {
                  visibleLimit: MAX_VISIBLE_NODES,
                }),
              );
              setLoadError(null);
              setFitRequest((value) => value + 1);
            }
          }}
        >
          {t('topology')}
        </button>
        <button
          type="button"
          className="btn btn-small"
          disabled={!current}
          onClick={() => {
            setDraftFilters(current?.filters ?? emptyFilters());
            setShowFilters((value) => !value);
          }}
        >
          {t('filters')}
        </button>
        <button
          type="button"
          className={`btn btn-small${showActivity ? ' is-active' : ''}`}
          onClick={() => setShowActivity((value) => !value)}
        >
          {t('activity')}
        </button>
        <button
          type="button"
          className={`btn btn-small${showAi ? ' is-active' : ''}`}
          disabled={!current}
          onClick={() => setShowAi((value) => !value)}
        >
          {t('aiHelp')}
        </button>
      </footer>
    </div>
  );
}
