/**
 * Centralized application constants (Technical Requirements §6):
 * no magic numbers or environment-dependent values scattered in components.
 */

/** How often the UI re-queries the service while Live. */
export const POLL_INTERVAL_MS = 3000;
/** First automatic-refresh delay after a failed service status query. */
export const REFRESH_FAILURE_INITIAL_BACKOFF_MS = 3000;
/** Automatic-refresh backoff ceiling while the service is unavailable. */
export const REFRESH_FAILURE_MAX_BACKOFF_MS = 30000;
/** Exponential growth factor for automatic-refresh backoff. */
export const REFRESH_FAILURE_BACKOFF_MULTIPLIER = 2;
/** Clock tick for the top-bar clock. */
export const CLOCK_INTERVAL_MS = 1000;
/** Per-process metric history points kept for sparklines. */
export const HISTORY_POINTS = 30;
/** Timeline playback cursor advance per tick, in event-time milliseconds. */
export const PLAYBACK_STEP_MS = 60_000;
export const PLAYBACK_TICK_MS = 500;
/** Maximum rows rendered in any data table before truncation note. */
export const MAX_TABLE_ROWS = 200;

/**
 * Topology rendering budgets (plan §4.7). A real machine can return
 * thousands of processes; rendering all of them created tens of
 * thousands of DOM nodes and a canvas hundreds of thousands of pixels
 * wide, freezing/blanking the WebView. The graph therefore renders a
 * bounded lazy-expansion frontier and reports the hidden remainder.
 * 48 leaves × 236px node pitch keeps the canvas under ~12k CSS pixels.
 */
export const MAX_TOPOLOGY_NODES = 144;
export const MAX_TOPOLOGY_LEAVES = 48;
export const MAX_TOPOLOGY_DEPTH = 24;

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
