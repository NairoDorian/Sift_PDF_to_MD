import type { JSX } from "@solidjs/web";
import { Show } from "solid-js";

/* The sieve between the PDF card and the Markdown card on the Convert page: built from the same
   strainer geometry as the mark (lib/brand.ts), strictly centred and mirror-symmetrical about
   x = 110 with no external guide lines. Raw PDF fragments fall straight vertically into the mouth
   of the strainer, tumble through the fine mesh, and emerge straight vertically below as Markdown
   tokens. Pure SVG + CSS keyframes: zero timers, zero cleanup, and full support for
   prefers-reduced-motion and Motion: Off. */

export type SiftFlowState = "idle" | "running" | "done" | "failed" | "cancelled";

const CX = 110;
const RIM_Y = 56;
const RX = 60;
const RY = 48;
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

/** Raw PDF line fragments centred strictly on CX = 110 (mirror-symmetrical lanes inside the
 * strainer mouth). Every bar is positioned from its exact horizontal centre (x = cx - w / 2) and
 * animates strictly along the vertical axis (translateY only) so nothing drifts sideways. */
const FEED_SPECS: readonly { cx: number; w: number; h: number; delay: number; bright: boolean }[] = [
  { cx: 110, w: 22, h: 2.8, delay: -0.05, bright: true },
  { cx: 82, w: 16, h: 2.2, delay: -0.44, bright: false },
  { cx: 138, w: 16, h: 2.2, delay: -0.98, bright: false },
  { cx: 96, w: 14, h: 2.4, delay: -1.32, bright: true },
  { cx: 124, w: 14, h: 2.4, delay: -0.68, bright: true },
  { cx: 74, w: 12, h: 2.1, delay: -1.16, bright: false },
  { cx: 146, w: 12, h: 2.1, delay: -0.24, bright: false },
  { cx: 110, w: 15, h: 2.3, delay: -0.82, bright: false },
  { cx: 92, w: 11, h: 2.0, delay: -0.18, bright: false },
  { cx: 128, w: 11, h: 2.0, delay: -1.48, bright: false },
];

/** Symmetrically balanced grains tumbling inside the bowl (x, y, radius, warm). */
const GRAINS: readonly [number, number, number, boolean][] = [
  [82, 73, 1.6, false],
  [138, 73, 1.6, false],
  [93, 78, 1.8, false],
  [127, 78, 1.8, false],
  [110, 75, 1.9, false],
  [89, 85, 1.7, true],
  [131, 85, 1.7, true],
  [101, 89, 1.9, true],
  [119, 89, 1.9, true],
  [110, 93, 2.1, true],
];

/** Seven symmetrical Markdown output columns centred strictly on x = 110 (14-unit pitch), 3 tokens
 * each, emerging directly beneath the curved bowl mesh and falling straight vertically down. */
const CHARS = "#|-*>[]`=~+1#|-*[]`>#";
const PERIOD = 1.8;
const BOTTOM = 206;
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
const BRAIN_STAGES = new Set(["refine", "describe"]);

export function SiftFlow(props: { state?: SiftFlowState; stage?: string }): JSX.Element {
  const phaseClass = () => {
    if (props.state !== "running") return "";
    const s = props.stage ?? "";
    if (PREP_STAGES.has(s)) return "phase-prep";
    if (BRAIN_STAGES.has(s)) return "phase-brain";
    return "phase-ocr";
  };

  return (
    <svg class={["sieve-svg", phaseClass()]} viewBox="14 0 192 200" aria-hidden="true">
      <defs>
        <clipPath id="sift-flow-bowl">
          <path d={`${BOWL}Z`} />
        </clipPath>
        <linearGradient id="sift-sweep-grad" x1="0" y1="0" x2="1" y2="0">
          <stop offset="0%" stop-color="var(--accent)" stop-opacity="0" />
          <stop offset="50%" stop-color="var(--accent)" stop-opacity="0.34" />
          <stop offset="100%" stop-color="var(--accent)" stop-opacity="0" />
        </linearGradient>
        <radialGradient id="sift-rim-glow" cx="50%" cy="50%" r="50%">
          <stop offset="0%" stop-color="var(--accent)" stop-opacity="0.28" />
          <stop offset="70%" stop-color="var(--accent)" stop-opacity="0.06" />
          <stop offset="100%" stop-color="var(--accent)" stop-opacity="0" />
        </radialGradient>
      </defs>

      {/* Raw PDF fragments falling straight down, strictly centred over the strainer mouth */}
      <g class="feed-stream">
        {FEED_SPECS.map((f) => (
          <rect
            class={["feed", { bright: f.bright }]}
            x={f.cx - f.w / 2}
            y={4}
            width={f.w}
            height={f.h}
            style={`animation-delay:${f.delay.toFixed(2)}s`}
          />
        ))}
      </g>

      {/* The strainer itself (clean mark silhouette, zero external guide lines) */}
      <g class="sieve">
        <ellipse class="sieve-glow" cx={CX} cy={RIM_Y} rx={RX - 4} ry={8} fill="url(#sift-rim-glow)" />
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
          <circle class="done-ring" cx={CX} cy={79} r={21} fill="none" />
          <path class="done-check" d="M100.5 79.5L107 86L120 72.5" fill="none" stroke-linecap="round" stroke-linejoin="round" />
        </g>
      </Show>

      {/* Seven symmetrical columns of Markdown syntax falling straight down from the net */}
      <g class="glyph-stream">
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
      </g>
    </svg>
  );
}
