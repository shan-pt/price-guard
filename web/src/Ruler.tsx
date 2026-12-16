import { useEffect, useRef, useState } from "react";
import { AssetRules, SourceReading } from "./guard";

// The "price ruler": every fresh reading as a dot on one price axis, with the band the sources must agree within
// (median ± max deviation). Dots inside the band agree; a dot outside is an outlier.
const USED = 0;
const OUTLIER = 5;
const AXIS_Y = 78;

interface Props {
  rows: SourceReading[];
  decimals: number;
  rules: AssetRules;
  name: (r: SourceReading) => string;
  usd: (v: bigint, decimals: number) => string;
}

export function Ruler({ rows, decimals, rules, name, usd }: Props) {
  // Draw at the real width (1 SVG unit = 1 CSS px), so text stays readable on phones.
  const box = useRef<HTMLElement>(null);
  const [W, setW] = useState(1000);
  const hasPts = rows.some((r) => (r.status === USED || r.status === OUTLIER) && r.price > 0n);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setW(Math.max(280, Math.round(e.contentRect.width))));
    ro.observe(el);
    return () => ro.disconnect();
  }, [hasPts]);
  const pts = rows.filter((r) => (r.status === USED || r.status === OUTLIER) && r.price > 0n);
  if (pts.length === 0) {
    return <p className="rulerEmpty">No fresh readings to compare, so there is nothing to agree on.</p>;
  }
  const scale = 10 ** decimals;
  const vals = pts.map((r) => Number(r.price) / scale);
  const sorted = [...vals].sort((a, b) => a - b);
  const mid = sorted.length / 2;
  const median = sorted.length % 2 ? sorted[Math.floor(mid)] : (sorted[mid - 1] + sorted[mid]) / 2;
  const dev = (median * rules.maxDeviationBps) / 10_000;
  const lo = median - dev;
  const hi = median + dev;
  let min = Math.min(lo, ...vals);
  let max = Math.max(hi, ...vals);
  const pad = (max - min) * 0.12;
  min -= pad;
  max += pad;
  const edge = W < 600 ? 44 : 40;
  const x = (v: number) => edge + ((v - min) / (max - min)) * (W - 2 * edge);
  const toBig = (v: number) => BigInt(Math.round(v * scale));

  return (
    <figure className="ruler" ref={box}>
      <svg width={W} height={150} viewBox={`0 0 ${W} 150`} role="img" aria-label={`Readings compared with the agreement band of ±${rules.maxDeviationBps / 100}% around the median`}>
        <rect className="band" x={x(lo)} y={AXIS_Y - 30} width={x(hi) - x(lo)} height={60} rx={6} />
        <line className="axis" x1={20} x2={W - 20} y1={AXIS_Y} y2={AXIS_Y} />
        <line className="median" x1={x(median)} x2={x(median)} y1={AXIS_Y - 38} y2={AXIS_Y + 38} />
        <text className="medianLabel" x={x(median)} y={AXIS_Y - 46} textAnchor="middle">
          median {usd(toBig(median), decimals)}
        </text>
        {x(hi) - x(lo) >= 190 ? (
          <>
            <text className="bandLabel" x={x(lo)} y={AXIS_Y + 58} textAnchor="middle">
              {usd(toBig(lo), decimals)}
            </text>
            <text className="bandLabel" x={x(hi)} y={AXIS_Y + 58} textAnchor="middle">
              {usd(toBig(hi), decimals)}
            </text>
          </>
        ) : (
          <text className="bandLabel" x={x(median)} y={AXIS_Y + 58} textAnchor="middle">
            band ±{(rules.maxDeviationBps / 100).toLocaleString("en-US")} %
          </text>
        )}
        {pts.map((r, i) => {
          const cy = AXIS_Y + (i - (pts.length - 1) / 2) * 14;
          return (
            <g key={r.oracle} className={r.status === OUTLIER ? "isOutlier" : ""}>
              <title>{`${name(r)}: ${usd(r.price, decimals)}${r.status === OUTLIER ? " (outlier)" : ""}`}</title>
              <circle className={`pt k${r.kind}`} cx={x(vals[i])} cy={cy} r={9} />
              {r.status === OUTLIER && (
                <text className="outlierLabel" x={x(vals[i])} y={cy - 16} textAnchor="middle">
                  outlier {usd(r.price, decimals)}
                </text>
              )}
            </g>
          );
        })}
      </svg>
      <figcaption>
        Shaded: the band the sources must agree within (±{(rules.maxDeviationBps / 100).toLocaleString("en-US")} % around the
        median). Each dot is one fresh oracle reading, in the colour shown in the table.
      </figcaption>
    </figure>
  );
}
