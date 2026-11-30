import type { JSX } from "@solidjs/web";
import { Show } from "solid-js";

/* The sieve between the PDF card and the Markdown card on the Convert page: built from the same
   strainer geometry as the mark (lib/brand.ts), strictly centred and mirror-symmetrical about
   x = 110. Pure SVG + CSS keyframes: zero timers, zero cleanup, and full support for
   prefers-reduced-motion and Motion: Off. */

export type SiftFlowState = "idle" | "running" | "done" | "failed" | "cancelled";

const CX = 110;
const RIM_Y = 54;
const RX = 60;
const RY = 50;
const HANDLE = 14;
const BOWL = `M${CX - RX} ${RIM_Y}A${RX} ${RY} 0 0 0 ${CX + RX} ${RIM_Y}`;
const FRAME = `M${CX - RX - HANDLE} ${RIM_Y}H${CX + RX + HANDLE}${BOWL}`;
const bowlY = (x: number) => RIM_Y + RY * Math.sqrt(Math.max(0, 1 - ((x - CX) / RX) ** 2));

/** Precision 45-degree mesh: mirrored about x = 110, crossing at (110, 74), 9-unit pitch. */
const NET = Array.from({ length: 27 }, (_, i) => {
  const k = i - 13;
  const c = 36 + k * 9;
  const d = 184 + k * 9;
  return `M${c + 34} 34L${c + 116} 116M${d - 34} 34L${d - 116} 116`;
}).join("");

/** Symmetrical raw PDF line fragments dropping into the strainer mouth (x, width, delay, tall). */
const FEEDS: readonly [number, number, number, boolean][] = [
  [100, 20, -0.05, true],
  [68, 16, -0.42, false],
  [136, 16, -0.96, false],
  [84, 13, -1.24, false],
  [123, 13, -0.68, false],
  [76, 14, -1.52, false],
  [130, 14, -0.22, false],
  [103, 14, -0.84, false],
];

/** Symmetrically balanced grains tumbling inside the bowl (x, y, radius, warm). */
const GRAINS: readonly [number, number, number, boolean][] = [
  [82, 74, 1.7, false],
  [138, 74, 1.7, false],
  [93, 79, 1.9, false],
  [127, 79, 1.9, false],
  [110, 76, 2.0, false],
  [89, 86, 1.8, true],
  [131, 86, 1.8, true],
  [101, 90, 2.0, true],
  [119, 90, 2.0, true],
  [110, 94, 2.2, true],
];

/** Seven symmetrical Markdown output columns centred on x = 110 (14-unit spacing), 3 tokens each. */
const CHARS = "#|-*>[]`=~+1#|-*[]`>#";
const PERIOD = 1.85;
const BOTTOM = 212;
const COLUMNS = [68, 82, 96, 110, 124, 138, 152] as const;
const GLYPHS = COLUMNS.flatMap((x, c) =>
  [0, 1, 2].map((k) => {
    const y = Math.round(bowlY(x)) + 5;
    const dist = Math.abs(x - CX);
    const outer = dist >= 28;
    return {
      x,
      y,
      outer,
      ch: CHARS[(c * 3 + k * 5) % CHARS.length],
      fall: BOTTOM - y,
      rest: Math.round(((BOTTOM - 22 - y) * (k + 0.45)) / 3),
      delay: (-((k * PERIOD) / 3 + ((c * 0.27) % PERIOD))).toFixed(2),
    };
  }),
);

const PREP_STAGES = new Set(["text", "layout", "build"]);

export function SiftFlow(props: { state?: SiftFlowState; stage?: string }): JSX.Element {
  const phaseClass = () => {
    if (props.state !== "running") return "";
    return props.stage && PREP_STAGES.has(props.stage) ? "phase-prep" : "phase-sift";
  };
  return (
    <svg class={["sieve-svg", phaseClass()]} viewBox="0 0 220 200" aria-hidden="true">
      <defs>
        <clipPath id="sift-flow-bowl">
          <path d={`${BOWL}Z`} />
        </clipPath>
        <linearGradient id="sift-sweep-grad" x1="0" y1="0" x2="1" y2="0">
          <stop offset="0%" stop-color="var(--accent)" stop-opacity="0" />
          <stop offset="50%" stop-color="var(--accent)" stop-opacity="0.32" />
          <stop offset="100%" stop-color="var(--accent)" stop-opacity="0" />
        </linearGradient>
        <radialGradient id="sift-rim-glow" cx="50%" cy="50%" r="50%">
          <stop offset="0%" stop-color="var(--accent)" stop-opacity="0.34" />
          <stop offset="70%" stop-color="var(--accent)" stop-opacity="0.08" />
          <stop offset="100%" stop-color="var(--accent)" stop-opacity="0" />
        </radialGradient>
      </defs>

      {/* Symmetrical precision guide rails connecting PDF card -> strainer -> Markdown card */}
      <g class="sieve-guides">
        <line class="guide-axis" x1={CX} y1={4} x2={CX} y2={44} />
        <line class="guide-axis" x1={CX} y1={112} x2={CX} y2={196} />
        <path class="guide-rail" d="M52 10L60 44M168 10L160 44" fill="none" />
        <path class="guide-ticks" d="M36 50V58M184 50V58" fill="none" />
      </g>

      {/* Raw PDF fragments drifting into the strainer mouth */}
      {FEEDS.map(([x, w, delay, tall]) => (
        <rect class={["feed", { tall }]} x={x} y={10} width={w} height={tall ? 3.2 : 2.3} style={`animation-delay:${delay}s`} />
      ))}

      {/* The strainer itself */}
      <g class="sieve">
        <ellipse class="sieve-glow" cx={CX} cy={RIM_Y} rx={RX - 2} ry={9} fill="url(#sift-rim-glow)" />
        <path class="sieve-body" d={`${BOWL}Z`} />
        <g clip-path="url(#sift-flow-bowl)">
          <path class="sieve-net" d={NET} fill="none" stroke-width="1.05" />
          <rect class="mesh-sweep" x={CX - RX - 56} y={RIM_Y} width={56} height={RY + 4} fill="url(#sift-sweep-grad)" />
          {GRAINS.map(([x, y, r, warm], i) => (
            <circle
              class={["grain", { warm }]}
              cx={x}
              cy={y}
              r={r}
              style={`animation-delay:${(-(i * 0.09)).toFixed(2)}s`}
            />
          ))}
        </g>
        <path class="sieve-frame" d={FRAME} fill="none" stroke-width="3.8" stroke-linecap="round" stroke-linejoin="round" />
      </g>

      {/* Crisp centered completion ring + checkmark when done */}
      <Show when={props.state === "done"}>
        <g class="done-mark">
          <circle class="done-ring" cx={CX} cy={78} r={22} fill="none" />
          <path class="done-check" d="M100.5 78.5L107 85L120 71.5" fill="none" stroke-linecap="round" stroke-linejoin="round" />
        </g>
      </Show>

      {/* Seven symmetrical columns of Markdown syntax cascading out of the net */}
      {GLYPHS.map((g) => (
        <text
          class={["glyph", { outer: g.outer }]}
          x={g.x}
          y={g.y}
          text-anchor="middle"
          style={`--fall:${g.fall}px;--rest:${g.rest}px;animation-delay:${g.delay}s`}
        >
          {g.ch}
        </text>
      ))}
    </svg>
  );
}
