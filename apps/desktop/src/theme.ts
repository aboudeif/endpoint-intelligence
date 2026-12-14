/**
 * Theme tokens and graph geometry — the single source for colors/sizes.
 * CSS custom properties in styles.css mirror these values per theme;
 * layout code reads the numeric geometry from here (§6).
 */
export const COLORS = {
  accent: '#2563eb',
  success: '#16a34a',
  warning: '#d97706',
  danger: '#dc2626',
  neutral: '#64748b',
  network: '#0891b2',
  file: '#9333ea',
  service: '#0f766e',
  resource: '#d97706',
} as const;

/** Graph canvas geometry (CSS pixels, pre-zoom, world coordinates). */
export const LAYOUT = {
  nodeWidth: 228,
  nodeHeight: 148,
  centerWidth: 272,
  centerHeight: 176,
  /** Distance from center to the first ring of neighbors. */
  ringRadius: 360,
  /** Extra radius per additional ring when a sector is crowded. */
  ringGap: 210,
  /** Minimum angular slot (radians) between neighbors in one sector. */
  minAngleStep: 0.42,
  zoomMin: 0.25,
  zoomMax: 2,
  zoomStep: 0.15,
  zoomDefault: 1,
  /** Padding kept around the fitted graph. */
  fitPadding: 48,
} as const;
