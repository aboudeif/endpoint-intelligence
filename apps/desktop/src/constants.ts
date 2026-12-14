/**
 * Centralized application constants (Technical Requirements §6):
 * no magic numbers or environment-dependent values scattered in components.
 */

/** Bounded neighborhood query: neighbors requested per graph level. */
export const GRAPH_QUERY_LIMIT = 100;
/** Default exploration depth: one relationship level (plan §7.3). */
export const GRAPH_DEPTH = 1;
/** Detailed nodes rendered at once before "show more" expansion. */
export const MAX_VISIBLE_NODES = 40;
/** Extra nodes revealed per "show more" step (still bounded). */
export const VISIBLE_NODE_STEP = 20;
/** Hard cap on rendered edges per neighborhood. */
export const MAX_VISIBLE_EDGES = 120;

/**
 * Live updates: IPC Subscribe cursor-replay batches replace the old
 * 3-second full-data polling. Resource values refresh on their own
 * separately controlled sampling interval by re-querying only the
 * current bounded neighborhood.
 */
export const SUBSCRIBE_INTERVAL_MS = 2000;
/** Max events accepted per subscribe replay batch (backpressure bound). */
export const SUBSCRIBE_BATCH_LIMIT = 500;
/** Events kept in the time rail store; oldest are dropped with a gap note. */
export const MAX_TIMELINE_EVENTS = 1000;
/** Initial timeline page size (bounded query, limit metadata shown). */
export const TIMELINE_EVENT_LIMIT = 500;
/** Timeline playback cursor advance per tick, in event-time milliseconds. */
export const PLAYBACK_STEP_MS = 60_000;
export const PLAYBACK_TICK_MS = 500;

/** Search: debounce and bounded result list. */
export const SEARCH_DEBOUNCE_MS = 300;
export const SEARCH_RESULT_LIMIT = 20;
export const SEARCH_MIN_CHARS = 2;

/** Resource sampling interval for the focused neighborhood values. */
export const RESOURCE_SAMPLE_INTERVAL_MS = 5000;
/** First retry delay after a failed service query. */
export const REFRESH_FAILURE_INITIAL_BACKOFF_MS = 3000;
/** Retry backoff ceiling while the service is unavailable. */
export const REFRESH_FAILURE_MAX_BACKOFF_MS = 30000;
/** Exponential growth factor for retry backoff. */
export const REFRESH_FAILURE_BACKOFF_MULTIPLIER = 2;

/** AI prompt evidence bounds. */
export const MAX_PROMPT_EVENTS = 25;
export const MAX_PROMPT_NEIGHBORS = 40;
export const MAX_PROMPT_RELATIONSHIPS = 60;

/** Short path display: keep at most this many trailing path segments. */
export const SHORT_PATH_SEGMENTS = 3;

/** Detail lines shown on one graph node card before truncation. */
export const MAX_NODE_LINES = 6;
/** Wheel-zoom sensitivity: zoom multiplier change per wheel delta unit. */
export const WHEEL_ZOOM_FACTOR = 0.0015;
/** Invisible edge stroke width (px) making thin edges clickable. */
export const EDGE_HIT_WIDTH = 14;
/** Event buttons rendered in the time rail (bounded DOM at event scale). */
export const MAX_EVENT_BUTTONS = 60;
/** Visible rows of the generated-prompt textarea in the AI sheet. */
export const AI_PROMPT_ROWS = 10;

export const COLLECTION_PROFILES = ['standard', 'deep', 'forensic'] as const;
export type CollectionProfile = (typeof COLLECTION_PROFILES)[number];

export const LANGUAGES = ['en', 'ar'] as const;
export type Language = (typeof LANGUAGES)[number];
export const DEFAULT_LANGUAGE: Language = 'en';

export const THEMES = ['light', 'dark'] as const;
export type ThemeName = (typeof THEMES)[number];
export const DEFAULT_THEME: ThemeName = 'light';

/** localStorage keys for UI-only preferences (never telemetry). */
export const STORAGE_KEYS = {
  language: 'ei.language',
  theme: 'ei.theme',
  cloudConsent: 'ei.cloudConsent',
} as const;

/** Error code returned by the Tauri shell when the service pipe is unreachable. */
export const SERVICE_UNAVAILABLE = 'service_unavailable';

/** Root center alias understood by the backend graph_neighborhood query. */
export const DEVICE_ROOT_ID = 'device';
