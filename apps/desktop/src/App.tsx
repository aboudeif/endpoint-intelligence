import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { api, control } from './api';
import {
  CLOCK_INTERVAL_MS,
  COLLECTION_PROFILES,
  DEFAULT_LANGUAGE,
  DEFAULT_THEME,
  HISTORY_POINTS,
  LANGUAGES,
  POLL_INTERVAL_MS,
  STORAGE_KEYS,
  type CollectionProfile,
  type Language,
  type ThemeName,
} from './constants';
import { DetailsPanel } from './components/DetailsPanel';
import { Ribbon, type Section } from './components/Ribbon';
import { TimelineDock } from './components/TimelineDock';
import { Topology, type EntityFilters, type SideCardData } from './components/Topology';
import {
  AiInsightsPanel,
  AiView,
  ConnectionTable,
  ControlView,
  InvestigationView,
  LooseTable,
  ProcessTable,
  ResourcesView,
  type PolicyDraft,
} from './components/Views';
import { formatBytes, formatClock, formatPercent } from './format';
import { directionFor, translate, type MessageKey } from './i18n';
import { layoutTopology } from './layout';
import {
  canRefresh,
  initialRefreshBackoff,
  recordRefreshFailure,
  recordRefreshSuccess,
} from './refreshPolicy';
import {
  normalizeAiStatusPayload,
  normalizeDetectionsPayload,
  normalizeFilesPayload,
  normalizeInvestigationsPayload,
  normalizePoliciesPayload,
  normalizeRegistryPayload,
  normalizeResourcesPayload,
  normalizeServicesPayload,
  normalizeStatusPayload,
  normalizeTimelinePayload,
  sanitizeConnections,
  sanitizeProcesses,
} from './normalize';
import { buildPrompt } from './prompt';
import { LAYOUT } from './theme';
import type {
  AiStatusPayload,
  ConnectionRecord,
  DetectionsPayload,
  EventEnvelope,
  FilesPayload,
  InvestigationsPayload,
  LooseRecord,
  PoliciesPayload,
  ProcessDetailsPayload,
  RegistryPayload,
  ResourcesPayload,
  ServicesPayload,
  StatusPayload,
  TopologyPayload,
} from './types';

interface PendingConfirm {
  body: string;
  run: () => Promise<void>;
}

const ALL_FILTERS: EntityFilters = {
  processes: true,
  network: true,
  files: true,
  services: true,
  resources: true,
};

function stored<T extends string>(key: string, allowed: readonly T[], fallback: T): T {
  try {
    const value = localStorage.getItem(key);
    return value && (allowed as readonly string[]).includes(value) ? (value as T) : fallback;
  } catch {
    return fallback;
  }
}

function download(filename: string, content: string, type: string) {
  const url = URL.createObjectURL(new Blob([content], { type }));
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = filename;
  anchor.click();
  URL.revokeObjectURL(url);
}

function Clock() {
  const [clock, setClock] = useState(() => new Date());
  useEffect(() => {
    const timer = window.setInterval(() => setClock(new Date()), CLOCK_INTERVAL_MS);
    return () => window.clearInterval(timer);
  }, []);
  return (
    <span className="clock" dir="ltr">
      {formatClock(clock)}
    </span>
  );
}

export default function App() {
  const [lang, setLang] = useState<Language>(() => stored(STORAGE_KEYS.language, LANGUAGES, DEFAULT_LANGUAGE));
  const [theme, setTheme] = useState<ThemeName>(() => stored(STORAGE_KEYS.theme, ['light', 'dark'], DEFAULT_THEME));
  const [section, setSection] = useState<Section>('home');
  const [live, setLive] = useState(true);
  const [search, setSearch] = useState('');
  const [searchFocused, setSearchFocused] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);

  const [status, setStatus] = useState<StatusPayload | null>(null);
  const [unavailable, setUnavailable] = useState<string | null>(null);
  const [topology, setTopology] = useState<TopologyPayload | null>(null);
  const [connections, setConnections] = useState<ConnectionRecord[]>([]);
  const [events, setEvents] = useState<EventEnvelope[]>([]);
  const [files, setFiles] = useState<FilesPayload | null>(null);
  const [registry, setRegistry] = useState<RegistryPayload | null>(null);
  const [services, setServices] = useState<ServicesPayload | null>(null);
  const [resources, setResources] = useState<ResourcesPayload | null>(null);
  const [detections, setDetections] = useState<DetectionsPayload | null>(null);
  const [investigations, setInvestigations] = useState<InvestigationsPayload | null>(null);
  const [ai, setAi] = useState<AiStatusPayload | null>(null);
  const [policies, setPolicies] = useState<PoliciesPayload | null>(null);
  const [details, setDetails] = useState<ProcessDetailsPayload | null>(null);

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
  const [zoom, setZoom] = useState<number>(LAYOUT.zoomDefault);
  const [filters, setFilters] = useState<EntityFilters>(ALL_FILTERS);
  const [confirm, setConfirm] = useState<PendingConfirm | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const [cloudConsent, setCloudConsent] = useState<boolean>(() => {
    try {
      return localStorage.getItem(STORAGE_KEYS.cloudConsent) === 'true';
    } catch {
      return false;
    }
  });

  const historyRef = useRef<Map<string, number[]>>(new Map());
  const refreshInFlightRef = useRef(false);
  const refreshBackoffRef = useRef(initialRefreshBackoff());
  const [historyTick, setHistoryTick] = useState(0);

  const t = useCallback((key: MessageKey) => translate(lang, key), [lang]);

  useEffect(() => {
    document.documentElement.lang = lang;
    document.documentElement.dir = directionFor(lang);
    try {
      localStorage.setItem(STORAGE_KEYS.language, lang);
    } catch { /* storage unavailable */ }
  }, [lang]);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      localStorage.setItem(STORAGE_KEYS.theme, theme);
    } catch { /* storage unavailable */ }
  }, [theme]);

  useEffect(() => {
    const report = (message: string) => {
      console.error('[endpoint-intelligence] interface error', message);
      setToast(`${t('frontendError')}: ${message}`);
    };
    const onError = (event: ErrorEvent) => report(event.message || String(event.error ?? ''));
    const onRejection = (event: PromiseRejectionEvent) =>
      report(event.reason instanceof Error ? event.reason.message : String(event.reason));
    window.addEventListener('error', onError);
    window.addEventListener('unhandledrejection', onRejection);
    return () => {
      window.removeEventListener('error', onError);
      window.removeEventListener('unhandledrejection', onRejection);
    };
  }, [t]);

  const refresh = useCallback(async (force = false) => {
    // At most one refresh in flight: the interval must not queue another
    // fan-out of pipe queries behind a slow/unavailable service.
    if (refreshInFlightRef.current) return;
    if (!canRefresh(refreshBackoffRef.current, Date.now(), force)) return;
    refreshInFlightRef.current = true;
    try {
    const statusResult = await api.status();
    if (!statusResult.ok) {
      refreshBackoffRef.current = recordRefreshFailure(refreshBackoffRef.current, Date.now());
      setUnavailable(statusResult.message);
      setStatus(null);
      setTopology(null);
      setConnections([]);
      setEvents([]);
      setFiles(null);
      setRegistry(null);
      setServices(null);
      setResources(null);
      setDetections(null);
      setInvestigations(null);
      setAi(null);
      setPolicies(null);
      return;
    }
    refreshBackoffRef.current = recordRefreshSuccess();
    setUnavailable(null);
    setStatus(normalizeStatusPayload(statusResult.data));

    const [topo, timeline, conns, fileRes, regRes, svcRes, resRes, detRes, invRes, aiRes, polRes] =
      await Promise.all([
        api.topology(),
        api.timeline(),
        api.connections(),
        api.files(),
        api.registry(),
        api.services(),
        api.resources(),
        api.detections(),
        api.investigations(),
        api.aiStatus(),
        api.policies(),
      ]);

    if (topo.ok) {
      const processes = sanitizeProcesses(topo.data.processes);
      const topologyConnections = sanitizeConnections(topo.data.connections);
      setTopology({ ...topo.data, processes, connections: topologyConnections });
      const currentIds = new Set(processes.map((proc) => proc.instance_id));
      for (const id of historyRef.current.keys()) {
        if (!currentIds.has(id)) historyRef.current.delete(id);
      }
      for (const proc of processes) {
        const series = historyRef.current.get(proc.instance_id) ?? [];
        series.push(proc.cpu_percent);
        historyRef.current.set(proc.instance_id, series.slice(-HISTORY_POINTS));
      }
      setHistoryTick((n) => n + 1);
      setSelectedId((prev) => {
        if (prev && processes.some((p) => p.instance_id === prev)) return prev;
        const firstRunning = processes.find((p) => p.status.toLowerCase().includes('run'));
        return (firstRunning ?? processes[0])?.instance_id ?? null;
      });
      if (!conns.ok) setConnections(topologyConnections);
    }
    if (timeline.ok) setEvents(normalizeTimelinePayload(timeline.data).events);
    if (conns.ok) setConnections(sanitizeConnections(conns.data.connections));
    if (fileRes.ok) setFiles(normalizeFilesPayload(fileRes.data));
    if (regRes.ok) setRegistry(normalizeRegistryPayload(regRes.data));
    if (svcRes.ok) setServices(normalizeServicesPayload(svcRes.data));
    if (resRes.ok) {
      const next = normalizeResourcesPayload(resRes.data);
      setResources((prev) => ({
        series: [...(prev?.series ?? []), ...next.series].slice(-HISTORY_POINTS),
      }));
    }
    if (detRes.ok) setDetections(normalizeDetectionsPayload(detRes.data));
    if (invRes.ok) setInvestigations(normalizeInvestigationsPayload(invRes.data));
    if (aiRes.ok) setAi(normalizeAiStatusPayload(aiRes.data));
    if (polRes.ok) setPolicies(normalizePoliciesPayload(polRes.data));
    } finally {
      refreshInFlightRef.current = false;
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    if (!live) return;
    const timer = window.setInterval(() => void refresh(), POLL_INTERVAL_MS);
    return () => window.clearInterval(timer);
  }, [live, refresh]);

  useEffect(() => {
    if (!selectedId || unavailable) {
      setDetails(null);
      return;
    }
    let cancelled = false;
    void api.processDetails(selectedId).then((result) => {
      if (!cancelled) setDetails(result.ok ? result.data : null);
    });
    return () => {
      cancelled = true;
    };
  }, [selectedId, unavailable]);

  const processes = useMemo(() => topology?.processes ?? [], [topology]);
  const selected = processes.find((p) => p.instance_id === selectedId) ?? null;
  const prompt = useMemo(
    () => buildPrompt(lang, selected, connections, events),
    [lang, selected, connections, events],
  );

  const resultsTruncated = Boolean(
    topology?.truncated ||
      files?.page?.truncated ||
      registry?.page?.truncated ||
      services?.page?.truncated ||
      detections?.page?.truncated ||
      investigations?.page?.truncated ||
      policies?.page?.truncated,
  );
  const counts = status?.counts ?? {
    running: processes.filter((p) => p.status.toLowerCase().includes('run')).length,
    suspended: processes.filter((p) => p.status.toLowerCase().includes('suspend')).length,
    exited: processes.filter((p) => p.status.toLowerCase().includes('exit')).length,
    connections: connections.length,
    events: events.length,
  };

  const lastResource = resources?.series[resources.series.length - 1];
  const side: SideCardData = useMemo(() => ({
    networkCount: connections.length,
    networkRxBps: processes.reduce((sum, p) => sum + p.net_rx_bps, 0),
    networkTxBps: processes.reduce((sum, p) => sum + p.net_tx_bps, 0),
    fileCount: files?.activities.length ?? 0,
    registryCount: registry?.changes.length ?? 0,
    serviceCount: services?.services.length ?? 0,
    cpuPercent: lastResource?.cpu ?? null,
    memoryLabel: lastResource
      ? lastResource.memory <= 100
        ? formatPercent(lastResource.memory)
        : formatBytes(lastResource.memory)
      : '—',
    diskBps: lastResource?.disk ?? null,
  }), [connections.length, processes, files, registry, services, lastResource]);

  const cpuHistory = useMemo(() => resources?.series.map((point) => point.cpu) ?? [], [resources]);
  const memoryHistory = useMemo(
    () => resources?.series.map((point) => point.memory) ?? [],
    [resources],
  );
  const diskHistory = useMemo(() => resources?.series.map((point) => point.disk) ?? [], [resources]);
  const toggleCollapsed = useCallback((id: string) => {
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }, []);

  const runControl = useCallback(
    async (action: string, params: Record<string, unknown>) => {
      const result = await control(action, params, true);
      setToast(result.ok ? t('actionDone') : `${t('actionFailed')}: ${result.message ?? ''}`);
      await refresh(true);
    },
    [refresh, t],
  );

  const askConfirm = useCallback((body: string, run: () => Promise<void>) => {
    setConfirm({ body, run });
  }, []);

  const confirmTerminate = useCallback(() => {
    if (!selected) return setToast(t('needSelection'));
    askConfirm(`${t('confirmTerminate')} (${selected.name}, ${t('pid')} ${selected.pid})`, () =>
      runControl('terminate_process', { instance_id: selected.instance_id, pid: selected.pid }),
    );
  }, [selected, askConfirm, runControl, t]);

  const confirmBlock = useCallback(() => {
    if (!selected) return setToast(t('needSelection'));
    askConfirm(`${t('confirmBlock')} (${selected.name}, ${t('pid')} ${selected.pid})`, () =>
      runControl('block_network', { instance_id: selected.instance_id, pid: selected.pid }),
    );
  }, [selected, askConfirm, runControl, t]);

  const createInvestigation = useCallback(async () => {
    if (!selected) return setToast(t('needSelection'));
    await runControl('create_investigation', {
      instance_id: selected.instance_id,
      pid: selected.pid,
      title: selected.name,
    });
    setSection('investigation');
  }, [selected, runControl, t]);

  const snapshot = useCallback(
    () =>
      JSON.stringify(
        { status, topology, connections, events, files, registry, services, resources, detections, investigations, ai, policies },
        null,
        2,
      ),
    [status, topology, connections, events, files, registry, services, resources, detections, investigations, ai, policies],
  );

  const onTool = useCallback(
    (toolId: string) => {
      switch (toolId) {
        case 'overview':
        case 'topology':
        case 'process-tree':
        case 'group':
        case 'layout':
          setSection('home');
          break;
        case 'expand':
          setCollapsed(new Set());
          break;
        case 'collapse': {
          const parents = new Set<string>();
          for (const p of processes) if (p.parent_instance_id) parents.add(p.parent_instance_id);
          setCollapsed(parents);
          break;
        }
        case 'zoom-in':
          setZoom((z) => Math.min(LAYOUT.zoomMax, z + LAYOUT.zoomStep));
          break;
        case 'zoom-out':
          setZoom((z) => Math.max(LAYOUT.zoomMin, z - LAYOUT.zoomStep));
          break;
        case 'fit': {
          const layout = layoutTopology(processes, collapsed);
          const available = Math.max(window.innerWidth * 0.52, 320);
          setZoom(Math.max(LAYOUT.zoomMin, Math.min(LAYOUT.zoomMax, available / Math.max(layout.width, 1))));
          break;
        }
        case 'live-view':
          setLive(true);
          void refresh();
          break;
        case 'history':
        case 'playback':
          setSection('timeline');
          break;
        case 'filters':
          setFilters(ALL_FILTERS);
          break;
        case 'search':
          searchRef.current?.focus();
          break;
        case 'highlight': {
          const top = [...processes].sort((a, b) => b.cpu_percent - a.cpu_percent)[0];
          if (top) {
            setSelectedId(top.instance_id);
            setSection('home');
          }
          break;
        }
        case 'investigate':
          setSection('investigation');
          break;
        case 'analyze':
        case 'generate-prompt':
        case 'ask-ai':
          setSection('ai');
          break;
        case 'capture':
        case 'export':
          download('endpoint-intelligence-snapshot.json', snapshot(), 'application/json');
          break;
        case 'report':
          download(
            'endpoint-intelligence-report.md',
            `# ${t('appName')}\n\n${prompt}\n`,
            'text/markdown',
          );
          break;
        case 'refresh':
          void refresh(true);
          break;
        case 'terminate':
          confirmTerminate();
          break;
        case 'block-network':
          confirmBlock();
          break;
        case 'create-policy':
          setSection('control');
          break;
        case 'create-investigation':
          void createInvestigation();
          break;
        default:
          break;
      }
    },
    [processes, collapsed, refresh, snapshot, prompt, t, confirmTerminate, confirmBlock, createInvestigation],
  );

  const searchMatches = useMemo(() => {
    const needle = search.trim().toLowerCase();
    if (!needle) return [];
    return processes
      .filter(
        (p) =>
          p.name.toLowerCase().includes(needle) ||
          String(p.pid).includes(needle) ||
          (p.path ?? '').toLowerCase().includes(needle),
      )
      .slice(0, 8);
  }, [search, processes]);

  const chips: { id: keyof EntityFilters | 'all'; label: MessageKey }[] = [
    { id: 'all', label: 'chipAll' },
    { id: 'processes', label: 'chipProcesses' },
    { id: 'network', label: 'chipNetwork' },
    { id: 'files', label: 'chipFiles' },
    { id: 'services', label: 'chipServices' },
    { id: 'resources', label: 'chipResources' },
  ];

  const profileValue = (COLLECTION_PROFILES as readonly string[]).includes(status?.profile ?? '')
    ? (status?.profile as CollectionProfile)
    : 'standard';
  const profileLabel: Record<CollectionProfile, MessageKey> = {
    standard: 'profileStandard',
    deep: 'profileDeep',
    forensic: 'profileForensic',
  };

  const centerView = () => {
    switch (section) {
      case 'processes':
        return (
          <ProcessTable processes={processes} selectedId={selectedId} onSelect={setSelectedId} t={t} />
        );
      case 'network':
        return <ConnectionTable connections={connections} t={t} />;
      case 'files':
        return (
          <div className="view-panel">
            <h2>{t('fileActivities')}</h2>
            <LooseTable rows={files?.activities ?? []} t={t} />
            <h2>{t('registryChanges')}</h2>
            <LooseTable rows={registry?.changes ?? []} t={t} />
          </div>
        );
      case 'services':
        return (
          <div className="view-panel">
            <h2>{t('servicesList')}</h2>
            <LooseTable rows={services?.services ?? []} t={t} />
          </div>
        );
      case 'resources':
        return <ResourcesView series={resources?.series ?? []} t={t} />;
      case 'timeline':
        return (
          <div className="view-panel">
            <h2>{t('eventsTab')}</h2>
            <LooseTable
              rows={events.map((e) => ({
                time: e.occurred_at,
                event_type: e.event_type,
                entity: e.entity_id ?? e.process_instance_id ?? '',
                event_id: e.event_id,
                provider: e.provider ?? '',
              }))}
              t={t}
            />
          </div>
        );
      case 'investigation':
        return (
          <InvestigationView
            detections={detections?.detections ?? []}
            investigations={investigations?.investigations ?? []}
            evidence={selected ? events.filter((e) => e.process_instance_id === selected.instance_id) : []}
            canCreate={Boolean(selected)}
            onCreate={() => void createInvestigation()}
            t={t}
          />
        );
      case 'ai':
        return (
          <AiView
            ai={ai}
            prompt={prompt}
            cloudConsent={cloudConsent}
            onCloudConsent={(enabled) => {
              if (enabled) {
                askConfirm(t('confirmCloud'), async () => {
                  setCloudConsent(true);
                  try { localStorage.setItem(STORAGE_KEYS.cloudConsent, 'true'); } catch { /* ignore */ }
                  await runControl('set_cloud_consent', { enabled: true });
                });
              } else {
                setCloudConsent(false);
                try { localStorage.setItem(STORAGE_KEYS.cloudConsent, 'false'); } catch { /* ignore */ }
                void runControl('set_cloud_consent', { enabled: false });
              }
            }}
            onCopyPrompt={() => {
              void navigator.clipboard?.writeText(prompt).then(() => setToast(t('promptCopied')));
            }}
            onDownloadPrompt={() => download('endpoint-intelligence-prompt.md', prompt, 'text/markdown')}
            onAsk={async (question) => {
              const result = await api.aiAsk(`${prompt}\n\n${question}`, cloudConsent);
              return result.ok ? result.data.answer : null;
            }}
            t={t}
          />
        );
      case 'control':
        return (
          <ControlView
            policies={policies}
            onCreatePolicy={(draft: PolicyDraft) =>
              askConfirm(t('confirmPolicyCreate'), () => runControl('create_policy', { ...draft }))
            }
            onApplyPolicy={(policy: LooseRecord) =>
              askConfirm(t('confirmPolicyApply'), () =>
                runControl('apply_policy', { policy_id: policy.id ?? null, name: policy.name ?? null }),
              )
            }
            t={t}
          />
        );
      case 'home':
      default:
        return (
          <Topology
            processes={processes}
            selectedId={selectedId}
            onSelect={setSelectedId}
            collapsed={collapsed}
            onToggleCollapse={toggleCollapsed}
            zoom={zoom}
            history={historyRef.current}
            historyVersion={historyTick}
            filters={filters}
            side={side}
            cpuHistory={cpuHistory}
            memoryHistory={memoryHistory}
            diskHistory={diskHistory}
            t={t}
          />
        );
    }
  };

  return (
    <div className="app">
      <header className="topbar">
        <div className="brand">
          <span className="brand-mark" aria-hidden="true">⬢</span>
          <div>
            <div className="brand-name">{t('appName')}</div>
            <div className="brand-tagline">{t('appTagline')}</div>
          </div>
        </div>
        <div className="topbar-spacer" />
        {status && (
          <span className="muted" title={status.collectors.map((c) => `${c.name}: ${c.status}`).join('\n')}>
            {t('serviceConnected')} · {status.hostname}
          </span>
        )}
        <button
          type="button"
          className={live ? 'live-indicator on' : 'live-indicator'}
          aria-label={live ? t('pauseLive') : t('resumeLive')}
          onClick={() => setLive(!live)}
        >
          <span className="dot dot-running" /> {live ? t('live') : t('paused')} {live ? '❚❚' : '▶'}
        </button>
        <Clock />
        <div className="search-box">
          <input
            ref={searchRef}
            type="search"
            value={search}
            placeholder={t('searchPlaceholder')}
            aria-label={t('toolSearch')}
            onChange={(e) => setSearch(e.target.value)}
            onFocus={() => setSearchFocused(true)}
            onBlur={() => window.setTimeout(() => setSearchFocused(false), 150)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && searchMatches[0]) {
                setSelectedId(searchMatches[0].instance_id);
                setSection('home');
              }
            }}
          />
          {searchFocused && search.trim() && (
            <div className="search-results">
              {searchMatches.length === 0 ? (
                <div className="search-result muted">{t('searchNoResults')}</div>
              ) : (
                searchMatches.map((p) => (
                  <button
                    key={p.instance_id}
                    type="button"
                    className="search-result"
                    onClick={() => {
                      setSelectedId(p.instance_id);
                      setSection('home');
                    }}
                  >
                    {p.name} · {t('pid')} {p.pid}
                  </button>
                ))
              )}
            </div>
          )}
        </div>
        <label className="topbar-select">
          {t('profile')}
          <select
            value={profileValue}
            onChange={(e) => {
              const next = e.target.value as CollectionProfile;
              askConfirm(t('confirmProfile'), () => runControl('set_profile', { profile: next }));
            }}
          >
            {COLLECTION_PROFILES.map((p) => (
              <option key={p} value={p}>{t(profileLabel[p])}</option>
            ))}
          </select>
        </label>
        <label className="topbar-select">
          {t('language')}
          <select value={lang} onChange={(e) => setLang(e.target.value as Language)}>
            <option value="en">English</option>
            <option value="ar">العربية</option>
          </select>
        </label>
        <button
          type="button"
          className="icon-button"
          aria-label={t('themeToggle')}
          onClick={() => setTheme(theme === 'light' ? 'dark' : 'light')}
        >
          {theme === 'light' ? '☾' : '☀'}
        </button>
      </header>

      <Ribbon section={section} onSection={setSection} onTool={onTool} t={t} />

      {unavailable && (
        <div className="banner banner-error" role="alert">
          <strong>{t('serviceUnavailable')}.</strong> {t('serviceUnavailableBody')}
          <span className="muted"> ({unavailable})</span>
          <button type="button" className="btn btn-small" onClick={() => void refresh(true)}>
            {t('refreshNow')}
          </button>
        </div>
      )}
      {!unavailable && resultsTruncated && (
        <div className="banner banner-warning" role="status">
          {t('truncatedResults')}
        </div>
      )}
      {toast && (
        <div className="toast" role="status" onClick={() => setToast(null)}>
          {toast}
        </div>
      )}

      <main className="workspace">
        <section className="center-column">
          <div className="chips-row">
            {chips.map((chip) => {
              const active = chip.id === 'all'
                ? Object.values(filters).every(Boolean)
                : filters[chip.id];
              return (
                <button
                  key={chip.id}
                  type="button"
                  className={active ? 'chip active' : 'chip'}
                  onClick={() => {
                    if (chip.id === 'all') setFilters(ALL_FILTERS);
                    else setFilters({ ...filters, [chip.id]: !filters[chip.id] });
                  }}
                >
                  {t(chip.label)} {chip.id !== 'all' && (active ? '✓' : '')}
                </button>
              );
            })}
            <div className="counts">
              <span><span className="dot dot-running" /> {t('statusRunning')} ({counts.running})</span>
              <span><span className="dot dot-suspended" /> {t('statusSuspended')} ({counts.suspended})</span>
              <span><span className="dot dot-exited" /> {t('statusExited')} ({counts.exited})</span>
            </div>
          </div>
          <div className="center-view">{centerView()}</div>
        </section>
        <DetailsPanel
          process={selected}
          details={details}
          connections={connections}
          fileActivities={files?.activities ?? []}
          cpuHistory={selected ? (historyRef.current.get(selected.instance_id) ?? []) : []}
          t={t}
        />
      </main>

      <div className="bottom-row">
        <TimelineDock
          events={events}
          processes={processes}
          onSelectProcess={(id) => {
            setSelectedId(id);
            setSection('home');
          }}
          t={t}
        />
        <AiInsightsPanel
          ai={ai}
          processName={selected?.name ?? null}
          onInvestigate={() => setSection('investigation')}
          onGeneratePrompt={() => setSection('ai')}
          onAskAi={() => setSection('ai')}
          t={t}
        />
      </div>

      {confirm && (
        <div className="modal-backdrop" role="presentation">
          <div className="modal" role="dialog" aria-modal="true" aria-label={t('confirmTitle')}>
            <h2>{t('confirmTitle')}</h2>
            <p>{confirm.body}</p>
            <div className="row-actions">
              <button type="button" className="btn" onClick={() => setConfirm(null)}>
                {t('cancel')}
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={async () => {
                  const pending = confirm;
                  setConfirm(null);
                  await pending.run();
                }}
              >
                {t('confirm')}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
