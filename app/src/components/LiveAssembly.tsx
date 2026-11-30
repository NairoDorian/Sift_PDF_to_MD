import type { JSX } from "@solidjs/web";
import { Show } from "solid-js";
import { Icon } from "./Icon";
import { gemmaModel, servers, type Job } from "../lib/store";

/* Live Markdown assembly view shown inside the Markdown card while a conversion runs.
   Replaces static skeleton bars with a structured, stage-aware miniature Markdown document that
   reflects what Sift is actually doing right now:
   1. Text layer & layout blocks assembling (# heading + crisp ink paragraphs)
   2. Table reading & PDF ground-truth cell verification (Surya 2.5)
   3. Local AI brain pass & figure description streaming (Gemma 4 scanning an extracted diagram
      frame and writing the grounded `> Image description:` blockquote line by line).

   Pure Solid reactive classes + CSS keyframes: zero timers, zero cleanup, full support for
   prefers-reduced-motion and Motion: Off. Never read props outside reactive JSX expressions. */

const STAGE_ORDER = ["text", "layout", "build", "surya", "refine", "describe"] as const;

function stageIndex(stage: string): number {
  const i = STAGE_ORDER.indexOf(stage as (typeof STAGE_ORDER)[number]);
  return i >= 0 ? i : 0;
}

function gemmaLabel(): string {
  return gemmaModel() === "e4b" ? "Gemma 4 E4B" : "Gemma 4 E2B";
}

function activeStatusText(j: Job): string {
  const sv = servers();
  const s = j.stage;
  if (s === "surya" && sv.surya === "starting") return "Starting Surya 2.5 locally...";
  if ((s === "refine" || s === "describe") && sv.gemma === "starting") return `Starting ${gemmaLabel()} locally...`;
  switch (s) {
    case "text":
      return "Reading PDF text layer";
    case "layout":
      return "Detecting layout blocks & reading order";
    case "build":
      return "Assembling headings, paragraphs & lists";
    case "surya":
      return "Reading tables, formulas & figure labels";
    case "refine":
      return "Refining heading hierarchy, split tables & formulas";
    case "describe":
      return "Describing extracted figures locally";
    default:
      return "Preparing local pipeline...";
  }
}

function activeEngineBadge(j: Job): string {
  const s = j.stage;
  const st = j.stages[s];
  const count = st && st.total > 0 ? ` · ${st.done}/${st.total}` : "";
  switch (s) {
    case "text":
      return `PDFium${count}`;
    case "layout":
      return `rf-detr${count}`;
    case "build":
      return `Core${count}`;
    case "surya":
      return `Surya 2.5${count}`;
    case "refine":
      return `${gemmaLabel()}${count}`;
    case "describe":
      return `${gemmaLabel()}${count}`;
    default:
      return "Local";
  }
}

export function LiveAssembly(props: { job: Job }): JSX.Element {
  const idx = () => stageIndex(props.job.stage);

  const textState = () => {
    const i = idx();
    if (i <= 2) return "active";
    return "done";
  };

  const tableState = () => {
    const st = props.job.stages.surya;
    if (props.job.stage === "surya") return "active";
    if (idx() > 3 || (st && st.total > 0 && st.done >= st.total)) return "done";
    if (idx() >= 2) return "queued";
    return "waiting";
  };

  const refineState = () => {
    if (!props.job.llm) return "off";
    const st = props.job.stages.refine;
    if (props.job.stage === "refine") return "active";
    if (idx() > 4 || (st && st.total > 0 && st.done >= st.total)) return "done";
    return "waiting";
  };

  const describeState = () => {
    if (!props.job.describe) return "off";
    const st = props.job.stages.describe;
    if (props.job.stage === "describe") return "active";
    if (st && st.total > 0 && st.done >= st.total) return "done";
    if (idx() >= 3) return "queued";
    return "waiting";
  };

  const descCount = () => {
    const st = props.job.stages.describe;
    if (!st || st.total <= 0) return "";
    const cur = Math.min(st.total, st.done + (props.job.stage === "describe" && st.done < st.total ? 1 : 0));
    return `${cur}/${st.total}`;
  };

  const suryaCount = () => {
    const st = props.job.stages.surya;
    return st && st.total > 0 ? `${st.done}/${st.total}` : "";
  };

  const pageCount = () => {
    const st = props.job.stages.build ?? props.job.stages.layout ?? props.job.stages.text;
    if (st && st.total > 0) return `${st.done}/${st.total} pages`;
    return props.job.pages > 0 ? `${props.job.pages} pages` : "";
  };

  return (
    <div class="md-sheet live-assembly" aria-live="polite">
      {/* Live stage activity strip */}
      <div class="la-head">
        <span class="dot accent live" />
        <span class="la-status ellipsis">{activeStatusText(props.job)}</span>
        <span class="la-engine">{activeEngineBadge(props.job)}</span>
      </div>

      {/* Miniature Markdown document assembling section by section */}
      <div class="la-doc">
        {/* 1. Heading + PDF text layer lines */}
        <div class={["la-block", "la-text-block", textState()]}>
          <div class="la-row-head">
            <span class="la-md-sig">#</span>
            <span class="la-ink la-title" />
            <span class="la-tag">
              <Show when={textState() === "done"} fallback={pageCount() || "text layer"}>
                <Icon name="check" size={11} /> text layer
              </Show>
            </span>
          </div>
          <div class="la-para">
            <span class="la-ink w88" />
            <span class="la-ink w64" />
          </div>
        </div>

        {/* 2. Markdown table extracted by Surya 2.5 and checked against the PDF */}
        <div class={["la-block", "la-table-block", tableState()]}>
          <div class="la-row-head">
            <span class="la-md-sig">|</span>
            <span class="la-label">Tables &amp; formulas</span>
            <span class="la-tag">
              <Show
                when={tableState() === "done"}
                fallback={tableState() === "active" ? `verifying ${suryaCount()}` : "queued"}
              >
                <Icon name="check" size={11} /> checked against PDF
              </Show>
            </span>
          </div>
          <div class="la-grid" aria-hidden="true">
            <div class="la-grid-sweep" />
            <div class="la-tr la-th">
              <span class="la-td"><i class="la-cell w62" /></span>
              <span class="la-td"><i class="la-cell w48" /></span>
              <span class="la-td"><i class="la-cell w56" /></span>
            </div>
            <div class="la-tr">
              <span class="la-td"><i class="la-cell w74" /><em class="la-tick" /></span>
              <span class="la-td"><i class="la-cell w42" /><em class="la-tick" /></span>
              <span class="la-td"><i class="la-cell w66" /><em class="la-tick" /></span>
            </div>
            <div class="la-tr">
              <span class="la-td"><i class="la-cell w58" /><em class="la-tick" /></span>
              <span class="la-td"><i class="la-cell w52" /><em class="la-tick" /></span>
              <span class="la-td"><i class="la-cell w70" /><em class="la-tick" /></span>
            </div>
          </div>
        </div>

        {/* 3. Local AI LLM refinement strip (always mounted when LLM pass is on -> zero height jump) */}
        <Show when={props.job.llm}>
          <div class={["la-block", "la-refine-block", refineState()]}>
            <div class="la-row-head">
              <svg class="la-brain-icon" viewBox="0 0 18 14" aria-hidden="true">
                <path d="M3 7L9 2.5L15 7L9 11.5Z" fill="none" stroke="currentColor" stroke-width="1" opacity="0.45" />
                <line x1="3" y1="7" x2="15" y2="7" stroke="currentColor" stroke-width="1" opacity="0.35" />
                <circle class="la-node n1" cx="3" cy="7" r="1.7" />
                <circle class="la-node n2" cx="9" cy="2.5" r="1.7" />
                <circle class="la-node n3" cx="9" cy="11.5" r="1.7" />
                <circle class="la-node n4" cx="15" cy="7" r="1.7" />
              </svg>
              <span class="la-label">LLM pass</span>
              <span class="la-chips">
                <span class="la-chip">## headings</span>
                <span class="la-chip">split tables</span>
                <span class="la-chip">formulas</span>
              </span>
              <span class="la-tag">
                <Show when={refineState() === "done"} fallback={refineState() === "active" ? gemmaLabel() : "queued"}>
                  <Icon name="check" size={11} /> refined
                </Show>
              </span>
            </div>
          </div>
        </Show>

        {/* 4. Extracted figure frame -> AI brain bridge -> streaming `> Image description:` */}
        <Show when={props.job.describe}>
          <div class={["la-block", "la-figure-block", describeState()]}>
            <div class="la-fig-frame" aria-hidden="true">
              <svg class="la-fig-svg" viewBox="0 0 88 54">
                {/* Precision corner reticles that highlight when Gemma inspects the figure */}
                <path class="la-fig-reticle" d="M4 10V4H10M78 4H84V10M4 44V50H10M78 50H84V44" fill="none" stroke-width="1" />
                {/* Technical figure diagram wireframe (axes + curve + data nodes) */}
                <path class="la-fig-axes" d="M12 11V43H76" fill="none" stroke-width="1.1" />
                <path class="la-fig-grid" d="M12 22H74M12 33H74M33 13V43M54 13V43" fill="none" stroke-width="0.7" />
                <path class="la-fig-curve" d="M15 39C25 37 31 22 44 19C56 16 65 15 73 13" fill="none" stroke-width="1.5" />
                <circle class="la-fig-pt p1" cx="28" cy="28" r="2.2" />
                <circle class="la-fig-pt p2" cx="46" cy="18.5" r="2.2" />
                <circle class="la-fig-pt p3" cx="68" cy="14" r="2.2" />
              </svg>
              <div class="la-fig-scan" />
              <span class="la-fig-label">300 DPI</span>
            </div>

            <div class="la-bridge" aria-hidden="true">
              <svg class="la-bridge-svg" viewBox="0 0 38 30">
                <line class="la-bridge-track" x1="1" y1="15" x2="35" y2="15" stroke-width="1" />
                <path class="la-bridge-arrow" d="M32 12.2L35.8 15L32 17.8" fill="none" stroke-width="1.1" stroke-linecap="round" stroke-linejoin="round" />
                <circle class="la-bridge-pulse" cx="4" cy="15" r="2.1" />
                <g class="la-brain-core">
                  <polygon points="18,5 26,15 18,25 10,15" fill="var(--surface)" stroke-width="1.1" />
                  <circle cx="18" cy="15" r="2.2" />
                </g>
              </svg>
            </div>

            <div class="la-desc-quote">
              <div class="la-row-head">
                <span class="la-md-sig">&gt;</span>
                <span class="la-label">Image description</span>
                <span class="la-tag">
                  <Show
                    when={describeState() === "done"}
                    fallback={describeState() === "active" ? (descCount() ? `figure ${descCount()}` : gemmaLabel()) : "queued"}
                  >
                    <Icon name="check" size={11} /> described
                  </Show>
                </span>
              </div>
              <div class="la-stream">
                <span class="la-stream-line l1"><i /></span>
                <span class="la-stream-line l2"><i /></span>
                <span class="la-stream-line l3"><i /></span>
                <span class="la-stream-line l4"><i /><b class="la-caret" /></span>
              </div>
            </div>
          </div>
        </Show>
      </div>
    </div>
  );
}
