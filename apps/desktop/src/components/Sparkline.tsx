interface SparklineProps {
  values: number[];
  color: string;
  width?: number;
  height?: number;
}

const DEFAULT_WIDTH = 56;
const DEFAULT_HEIGHT = 18;
const PADDING = 2;

/** Tiny inline trend line; renders nothing meaningful for <2 points. */
export function Sparkline({ values, color, width = DEFAULT_WIDTH, height = DEFAULT_HEIGHT }: SparklineProps) {
  if (values.length < 2) {
    return <svg width={width} height={height} aria-hidden="true" />;
  }
  const max = values.reduce((current, value) => Math.max(current, value), 1);
  const min = values.reduce((current, value) => Math.min(current, value), 0);
  const range = max - min || 1;
  const stepX = (width - PADDING * 2) / (values.length - 1);
  const points = values
    .map((v, i) => {
      const x = PADDING + i * stepX;
      const y = height - PADDING - ((v - min) / range) * (height - PADDING * 2);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(' ');
  return (
    <svg width={width} height={height} aria-hidden="true">
      <polyline points={points} fill="none" stroke={color} strokeWidth="1.5" strokeLinejoin="round" />
    </svg>
  );
}
