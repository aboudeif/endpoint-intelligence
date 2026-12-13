/**
 * Theme tokens and layout metrics — the single source for colors/sizes.
 * CSS custom properties in styles.css mirror these values per theme;
 * canvas/SVG code reads the numeric layout constants from here.
 */
export const COLORS = {
  accent: '#2563eb',
  accentSoft: '#dbeafe',
  success: '#16a34a',
  warning: '#d97706',
  danger: '#dc2626',
  neutral: '#64748b',
  sparkCpu: '#16a34a',
  sparkMemory: '#9333ea',
  sparkDisk: '#16a34a',
  sparkNetwork: '#2563eb',
} as const;

/** Topology canvas geometry (CSS pixels, pre-zoom). */
export const LAYOUT = {
  nodeWidth: 208,
  nodeHeight: 92,
  nodeGapX: 28,
  nodeGapY: 64,
  canvasPadding: 24,
  sideCardWidth: 176,
  sideCardHeight: 76,
  sideCardGap: 18,
  zoomMin: 0.25,
  zoomMax: 2,
  zoomStep: 0.15,
  zoomDefault: 1,
} as const;

/** Risk-score thresholds for the AI Insights gauge. */
export const RISK = {
  mediumAt: 40,
  highAt: 70,
  max: 100,
} as const;

export function riskLevel(score: number): 'low' | 'medium' | 'high' {
  if (score >= RISK.highAt) return 'high';
  if (score >= RISK.mediumAt) return 'medium';
  return 'low';
}
