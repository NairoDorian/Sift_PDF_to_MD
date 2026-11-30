import type { JSX } from "@solidjs/web";
import { createEffect, createSignal, For, Show } from "solid-js";
import { Icon } from "../components/Icon";
import { LiveAssembly } from "../components/LiveAssembly";
import { MarkdownPreview } from "../components/MarkdownPreview";
import { SiftFlow } from "../components/SiftFlow";
import { Callout, DocGlyph, Group, PageHead, Progress, Seg, Setting, Toggle } from "../components/ui";
import { clock, dirName, fileName, joinPath, plural, seconds, size, stem } from "../lib/format";
import {
  STAGES,
  cancelConvert,
  chooseInput,
  clearJob,
  converting,
  dragOver,
  input,
  inputError,
  inputInfo,
  job,
  openPath,
  pickFolder,
  pickPdf,
  ready,
  revealPath,
  runOptions,
  saveSetting,
  setPage,
  setRunOptions,
  settings,
  setupSteps,
  startConvert,
  type Job,
} from "../lib/store";

/* The Convert page is laid out as what happens: the PDF on top, the sieve under it (the pipeline's
   stages on its left, Convert on its right), the Markdown at the bottom. The options beside it are
   the saved defaults (the command line reads the same settings file); the "this run" ones are
   not saved. */

const STAGE_LABEL: Record<string, string> = {
  text: "Text layer",
  layout: "Layout",
  build: "Pages",
  surya: "Tables, formulas, scans",
  refine: "LLM pass",
  describe: "Image descriptions",
};

type StageState = "off" | "pending" | "active" | "done";

function stageState(j: Job | null, s: (typeof STAGES)[number], llm: boolean, describe: boolean): StageState {
  if ((s === "refine" && !llm) || (s === "describe" && !describe)) return "off";
  if (!j) return "pending";
  if (j.state === "done") return "done";
  const order = STAGES.filter((x) => (x === "refine" ? j.llm : x === "describe" ? j.describe : true));
  const i = order.indexOf(s);
  const furthest = order.reduce((acc, x, k) => (j.stages[x] ? k : acc), -1);
  const st = j.stages[s];
  // a later stage has started: this one is over (layout goes on while pages are built)
  if (i < furthest && !(s === "layout" && order[furthest] === "build")) return "done";
  if (st && st.total > 0 && st.done >= st.total) return "done";
  if (st && j.state === "running") return "active";
  return "pending";
}

function Stages(): JSX.Element {
  const llm = () => job()?.llm ?? settings()?.llm.enabled ?? true;
  const describe = () => job()?.describe ?? settings()?.convert.describer !== "off";
  return (
    <div class="stages" aria-label="Pipeline">
      <For each={STAGES}>
        {(s) => {
          const state = () => stageState(job(), s, llm(), describe());
          const count = () => job()?.stages[s];
          return (
            <div class={["stage-row", state()]}>
              <span class="mark">
                <Show when={state() === "done"} fallback={<Show when={state() === "active"} fallback={<span class="dot" />}><span class="spinner" /></Show>}>
                  <Icon name="check" size={13} />
                </Show>
              </span>
              <span class="ellipsis">{STAGE_LABEL[s]}</span>
              <Show when={state() === "off"} fallback={<Show when={count()}>{(c) => <span class="n">{`${c().done}/${c().total}`}</span>}</Show>}>
                <span class="n">off</span>
              </Show>
            </div>
          );
        }}
      </For>
    </div>
  );
}

function pagesError(spec: string): string | null {
  const trimmed = spec.trim();
  if (!trimmed) return null;
  for (const raw of trimmed.split(",")) {
    const part = raw.trim();
    if (!part) return "Remove extra commas in page range.";
    if (part.includes("-")) {
      const pieces = part.split("-");
      if (pieces.length !== 2) return `Invalid range "${part}".`;
      const [a, b] = pieces.map((s) => s.trim());
      if (!a && !b) return `Invalid range "${part}".`;
      if (a && !/^[1-9]\d*$/.test(a)) return `Invalid page number "${a}".`;
      if (b && !/^[1-9]\d*$/.test(b)) return `Invalid page number "${b}".`;
      if (a && b && Number(a) > Number(b)) return `Range "${part}" is reversed.`;
    } else if (!/^[1-9]\d*$/.test(part)) {
      return `Invalid page number "${part}".`;
    }
  }
  return null;
}

function PdfCard(): JSX.Element {
  const choosePdf = async () => {
    const p = await pickPdf();
    if (p) await chooseInput(p);
  };
  const chooseFolder = async () => {
    const p = await pickFolder("Choose a folder of PDFs");
    if (p) await chooseInput(p);
  };
  const info = () => inputInfo();
  return (
    <div class={["card drop", { empty: !input(), over: dragOver() }]}>
      <span class="card-tag">{info()?.kind === "folder" ? "Folder of PDFs" : "PDF"}</span>
      <Show
        when={input()}
        fallback={
          <div class="drop-empty">
            <DocGlyph kind="pdf" dim />
            <div class="hint">
              <b>Drop a PDF or a folder of PDFs here</b>
              <span class="muted small">or browse to select one. Your files never leave this computer.</span>
            </div>
            <button class="btn primary" onClick={choosePdf}>
              <Icon name="pdf" size={15} /> Choose PDF
            </button>
            <button class="btn" onClick={chooseFolder}>
              <Icon name="folder" size={15} /> Folder
            </button>
          </div>
        }
      >
        <div class="drop-file">
          <DocGlyph kind={info()?.kind === "folder" ? "folder" : "pdf"} />
          <div class="meta">
            <div class="name ellipsis" title={input()}>
              {info()?.name ?? fileName(input())}
            </div>
            <div class="path ellipsis" title={info()?.dir ?? dirName(input())}>
              {info()?.dir ?? dirName(input())}
            </div>
            <div class="small">
              <Show when={inputError()} fallback={<span class="muted">{describeInput()}</span>}>
                <span class="error-text">{inputError()}</span>
              </Show>
            </div>
          </div>
          <Show when={!converting()}>
            <button class="btn sm" onClick={choosePdf}>
              PDF...
            </button>
            <button class="btn sm" onClick={chooseFolder}>
              Folder...
            </button>
            <button class="btn sm icon ghost" title="Clear selection" onClick={() => chooseInput("")}>
              <Icon name="x" size={14} />
            </button>
          </Show>
        </div>
      </Show>
    </div>
  );
}

function describeInput(): string {
  const i = inputInfo();
  if (!i) return "Reading...";
  if (i.kind === "folder") {
    const top = i.pdfs ?? 0;
    const all = i.pdfs_all ?? top;
    return `${plural(top, "PDF")}${all > top ? ` (${all} including subfolders)` : ""}`;
  }
  return [i.pages != null ? plural(i.pages, "page") : null, i.size != null ? size(i.size) : null].filter(Boolean).join(" · ");
}

function Sifter(): JSX.Element {
  const [now, setNow] = createSignal(Date.now());
  createEffect(
    () => converting(),
    (running) => {
      if (!running) return;
      setNow(Date.now());
      const t = setInterval(() => setNow(Date.now()), 1000);
      return () => clearInterval(t);
    },
  );
  const elapsed = () => {
    const j = job();
    return j ? clock((j.ended ?? now()) - j.started) : "";
  };
  const pageErr = () => pagesError(runOptions().pages);
  const canStart = () => !!input() && ready() && !inputError() && !pageErr() && !converting();
  return (
    <div class="sifter">
      <Stages />
      <SiftFlow state={job()?.state ?? "idle"} stage={job()?.stage ?? ""} />
      <div class="action">
        <Show
          when={converting()}
          fallback={
            <>
              <button id="start-convert" class="btn primary lg" disabled={!canStart()} onClick={() => void startConvert()}>
                <Icon name="play" size={14} /> Convert
              </button>
              <span class={["small", pageErr() ? "error-text" : "muted"]}>
                {!ready()
                  ? setupSteps()[0] && setupSteps()[1] && setupSteps()[2] && !setupSteps()[3]
                    ? "Download missing model(s) on the Models page"
                    : "Complete setup first"
                  : !input()
                    ? "Select a PDF or folder first"
                    : pageErr() ?? describeInput()}
              </span>
            </>
          }
        >
          <button id="cancel-convert" class="btn danger" disabled={job()?.cancelling} onClick={() => void cancelConvert()}>
            <Icon name="stop" size={13} /> {job()?.cancelling ? "Cancelling..." : "Cancel"}
          </button>
          <span class="clock">{elapsed()}</span>
          <span class="small muted">
            {(job()?.files ?? 1) > 1 ? `File ${(job()?.fileIndex ?? 0) + 1} of ${job()?.files} · ` : ""}
            {Math.round((job()?.progress ?? 0) * 100)}%
          </span>
        </Show>
      </div>
    </div>
  );
}

/** Where the Markdown goes: the output folder of this run, or next to the PDF. */
function outputPlace(): string {
  const o = runOptions().output;
  const i = inputInfo();
  if (o) return i?.kind === "pdf" ? joinPath(o, stem(i.name)) : o;
  if (!i) return "Next to the PDF, in a matching subfolder";
  return i.kind === "pdf" ? joinPath(i.dir, stem(i.name)) : i.path;
}

/** What Cancel left behind, true for one PDF or a folder: the PDF in progress is never written
 * (Runtime::check_cancel), files finished before it are complete. */
function cancelNote(j: Job): string {
  const written = j.results.filter((r) => !r.error).length;
  if (j.kind === "pdf") {
    return written
      ? "Cancelled after the Markdown was written — the file is complete."
      : "Cancelled. Nothing was written, and any existing Markdown for this PDF was left untouched. Model servers have stopped.";
  }
  const kept = written ? `the ${plural(written, "file")} converted so far ${written === 1 ? "is" : "are"} complete; nothing else was written` : "nothing was written";
  return `Cancelled. ${kept.charAt(0).toUpperCase()}${kept.slice(1)}. Model servers have stopped.`;
}

function MarkdownCard(): JSX.Element {
  const j = () => job();
  const single = () => {
    const r = j()?.results ?? [];
    return j()?.kind === "pdf" && r.length === 1 && !r[0].error ? r[0] : null;
  };
  const chooseOutput = async () => {
    const p = await pickFolder("Choose output folder");
    if (p) setRunOptions((o) => ({ ...o, output: p }));
  };
  const stat = (k: string) => single()?.stats[k] ?? 0;
  const idleSummary = () =>
    `Includes images at ${settings()?.convert.image_dpi ?? 300} DPI${settings()?.convert.describer !== "off" ? ", figure descriptions," : ""} and a verification report`;
  const subtitle = () => {
    const cur = j();
    if (!cur) return idleSummary();
    if (cur.state === "running") return "Converting locally...";
    if (cur.state === "cancelled") return "Conversion cancelled";
    if (cur.state === "failed") return "Conversion failed";
    const s = single();
    if (s) return `Done in ${seconds(s.seconds)}`;
    return `Done in ${clock((cur.ended ?? cur.started) - cur.started)}${cur.results.length > 1 ? ` · ${plural(cur.results.filter((r) => !r.error).length, "file")} converted` : ""}${cur.skipped ? ` · ${cur.skipped} already up to date` : ""}`;
  };
  return (
    <div class={["card result", { done: j()?.state === "done", failed: j()?.state === "failed" }]}>
      <span class="card-tag">Markdown</span>
      <div class="result-head">
        <DocGlyph kind="md" dim={!j()} />
        <div class="meta">
          <div class="name ellipsis">
            <Show when={single()} fallback={inputInfo()?.kind === "folder" ? "One Markdown file per PDF" : inputInfo() ? `${stem(inputInfo()!.name)}.md` : "Markdown"}>
              {(r) => <>{fileName(r().md ?? "")}</>}
            </Show>
          </div>
          <div class="path ellipsis" title={outputPlace()}>
            {single() ? dirName(single()!.md ?? "") : outputPlace()}
          </div>
          <div class="small muted">{subtitle()}</div>
        </div>
        <Show
          when={j() && !converting()}
          fallback={
            <Show when={!converting()}>
              <button class="btn sm" onClick={chooseOutput}>
                Output folder...
              </button>
              <Show when={runOptions().output}>
                <button class="btn sm icon ghost" title="Reset to default (next to the PDF)" onClick={() => setRunOptions((o) => ({ ...o, output: "" }))}>
                  <Icon name="undo" size={14} />
                </button>
              </Show>
            </Show>
          }
        >
          <button class="btn sm icon ghost" title="Clear result" onClick={clearJob}>
            <Icon name="x" size={14} />
          </button>
        </Show>
      </div>

      <Show when={j()}>
        {(cur) => (
          <>
            <Show when={cur().state === "running"}>
              <div style={{ "margin-top": "12px" }}>
                <Progress value={cur().progress} max={1} />
              </div>
              <LiveAssembly job={cur()} />
            </Show>

            <Show when={cur().state === "failed" || cur().state === "cancelled"}>
              <div style={{ "margin-top": "12px" }}>
                <Callout kind={cur().state === "failed" ? "error" : "warn"}>
                  {cur().state === "cancelled" ? cancelNote(cur()) : cur().error ?? "The conversion stopped."}
                </Callout>
              </div>
            </Show>

            <Show when={single()}>
              {(r) => (
                <>
                  <div class="row" style={{ "margin-top": "12px" }}>
                    <button class="btn primary" onClick={() => openPath(r().md ?? "")}>
                      <Icon name="markdown" size={15} /> Open Markdown
                    </button>
                    <button class="btn" onClick={() => revealPath(r().md ?? "")}>
                      <Icon name="folder" size={15} /> Show in folder
                    </button>
                    <Show when={r().report}>
                      <button class="btn" onClick={() => openPath(r().report ?? "")}>
                        <Icon name="report" size={15} /> Report
                      </button>
                    </Show>
                  </div>
                  <div class="box" style={{ "margin-top": "12px" }}>
                    <div class="stats four">
                      <div>
                        <div class="stat-label">Pages</div>
                        <div class="stat-value">{stat("pages")}</div>
                      </div>
                      <div>
                        <div class="stat-label">Tables</div>
                        <div class="stat-value">{stat("tables")}</div>
                      </div>
                      <div>
                        <div class="stat-label">Images</div>
                        <div class="stat-value">{r().images}</div>
                        <Show when={stat("described")}>
                          <div class="small muted mono">{stat("described")} described</div>
                        </Show>
                      </div>
                      <div>
                        <div class="stat-label">Values fixed</div>
                        <div class="stat-value" title="Table values automatically corrected to match the PDF text layer">
                          {stat("table_values_corrected")}
                        </div>
                        <Show when={stat("table_values_unresolved") > 0}>
                          <div class="small warn-text mono">{stat("table_values_unresolved")} to review</div>
                        </Show>
                      </div>
                    </div>
                  </div>
                  <Show when={cur().preview}>
                    <MarkdownPreview text={cur().preview} images={cur().previewImages} previewKey={`${r().md ?? ""}:${cur().ended ?? 0}`} />
                  </Show>
                </>
              )}
            </Show>

            {/* one PDF's error or cancellation is the callout above; a folder lists its files */}
            <Show when={cur().kind === "folder" && cur().results.length > 0}>
              <div class="file-list">
                <For each={cur().results} keyed={(r) => r.file}>
                  {(r) => (
                    <div class="item">
                      <Icon name={r().error ? "alert" : "markdown"} size={14} class={r().cancelled ? "warn-text" : r().error ? "error-text" : "accent-text"} />
                      <span class="ellipsis" style={{ flex: "1" }} title={r().error ?? r().md ?? r().file}>
                        {r().md ? fileName(r().md!) : fileName(r().file)}
                        <Show when={r().error}>
                          <span class={r().cancelled ? "warn-text" : "error-text"}> · {r().error}</span>
                        </Show>
                      </span>
                      <Show when={r().md}>
                        <span class="muted small mono">{seconds(r().seconds)}</span>
                        <Show when={r().report}>
                          <button class="btn sm ghost icon" title="Open report" onClick={() => openPath(r().report ?? "")}>
                            <Icon name="report" size={13} />
                          </button>
                        </Show>
                        <button class="btn sm ghost icon" title="Open Markdown" onClick={() => openPath(r().md ?? "")}>
                          <Icon name="external" size={13} />
                        </button>
                        <button class="btn sm ghost icon" title="Show in folder" onClick={() => revealPath(r().md ?? "")}>
                          <Icon name="folder" size={13} />
                        </button>
                      </Show>
                    </div>
                  )}
                </For>
              </div>
            </Show>
          </>
        )}
      </Show>
    </div>
  );
}

function Options(): JSX.Element {
  const s = () => settings();
  const off = () => !s() || converting();
  const describeOn = () => (s()?.convert.describer ?? "gemma") !== "off";
  const llmOn = () => s()?.llm.enabled ?? true;
  const dpis = () => {
    const cur = s()?.convert.image_dpi ?? 300;
    const base = [150, 200, 300, 400, 600];
    return base.includes(cur) ? base : [...base, cur].sort((a, b) => a - b);
  };
  return (
    <Group title="Options" aside={<span class="small muted">Saved</span>}>
      <Setting
        title="Image descriptions"
        desc="Gemma describes every extracted figure"
        info="Runs your active local Gemma 4 model on each extracted diagram, chart, or photo and writes a structured '> Image description:' blockquote right under the image so figures become searchable in Obsidian and readable by AI tools. Turning this off skips figure descriptions for much faster runs."
        infoDefault="On (Gemma 4)"
        infoAlign="right"
      >
        <Toggle
          label="Image descriptions"
          disabled={off()}
          checked={describeOn()}
          onChange={(v) => saveSetting("convert", "describer", v ? "gemma" : "off")}
        />
      </Setting>
      <Setting
        sub
        compact
        title="Read figure labels"
        desc="Surya reads text inside raster figures first"
        info="Before Gemma describes a raster figure or schematic, Surya 2.5 reads its tiny labels, pin names, and axis numbers and passes those exact spellings to Gemma. Prevents misread part numbers and units at very little extra time."
        infoDefault="On"
        infoAlign="right"
        disabled={off() || !describeOn()}
      >
        <Toggle
          label="Read figure labels"
          disabled={off() || !describeOn()}
          checked={s()?.describe.figure_ocr ?? true}
          onChange={(v) => saveSetting("describe", "figure_ocr", v)}
        />
      </Setting>
      <Setting
        sub
        compact
        title="Description thinking"
        desc="Gemma chain-of-thought for figures"
        info="Enables Gemma's internal thinking tokens while describing figures. Can improve reasoning on very dense schematics or multi-curve plots, but noticeably increases conversion time per image. Off is recommended for fast, grounded descriptions."
        infoDefault="Off"
        infoAlign="right"
        disabled={off() || !describeOn()}
      >
        <Toggle
          label="Description thinking"
          disabled={off() || !describeOn()}
          checked={s()?.gemma.reasoning === "on"}
          onChange={(v) => saveSetting("gemma", "reasoning", v ? "on" : "off")}
        />
      </Setting>

      <Setting
        title="LLM pass"
        desc="Headings, split tables, formulas, review"
        info="Runs Gemma 4 after Surya to refine unnumbered heading hierarchy, join tables broken across page breaks, recover missing equations, and run a guarded review on tables that failed PDF cross-checks (any edit not grounded in the PDF text is automatically refused)."
        infoDefault="On"
        infoAlign="right"
      >
        <Toggle label="LLM pass" disabled={off()} checked={llmOn()} onChange={(v) => saveSetting("llm", "enabled", v)} />
      </Setting>
      <Setting
        sub
        compact
        title="LLM thinking"
        desc="Reasoning during heading & table passes"
        info="Turns on Gemma's chain-of-thought reasoning during the LLM pass (heading levels and split-table merges). Measured to raise unnumbered heading hierarchy accuracy from 13/23 to 23/23; turn off for faster LLM passes on long PDFs."
        infoDefault="On"
        infoAlign="right"
        disabled={off() || !llmOn()}
      >
        <Toggle
          label="LLM thinking"
          disabled={off() || !llmOn()}
          checked={s()?.llm.reasoning ?? true}
          onChange={(v) => saveSetting("llm", "reasoning", v)}
        />
      </Setting>
      <Setting
        sub
        compact
        title="Join split tables"
        desc="Merge tables broken across page breaks"
        info="Detects tables that continue onto the next page and asks Gemma (looking at both table crops) whether to stitch them into one continuous table. Keeps long pinouts and electrical spec tables intact."
        infoDefault="On"
        infoAlign="right"
        disabled={off() || !llmOn()}
      >
        <Toggle
          label="Join split tables"
          disabled={off() || !llmOn()}
          checked={s()?.llm.table_merge ?? true}
          onChange={(v) => saveSetting("llm", "table_merge", v)}
        />
      </Setting>
      <Setting
        sub
        compact
        title="Refine headings"
        desc="Fix unnumbered # / ## / ### hierarchy"
        info="Uses 3-vote majority with Gemma to assign clean Markdown heading depths (#, ##, ###) to unnumbered headings so the document outline matches the PDF's real structure in Obsidian and GitHub."
        infoDefault="On"
        infoAlign="right"
        disabled={off() || !llmOn()}
      >
        <Toggle
          label="Refine headings"
          disabled={off() || !llmOn()}
          checked={s()?.llm.headings ?? true}
          onChange={(v) => saveSetting("llm", "headings", v)}
        />
      </Setting>

      <Setting
        title="Scanned PDF"
        desc="Full-page OCR, ignoring text layer"
        info="By default (Hybrid), Sift reads digital body text directly from the PDF text layer (exact and instant) and sends only tables, formulas, and bad pages to Surya. Turn this on to ignore broken/misaligned embedded text and have Surya OCR every page."
        infoDefault="Off (Hybrid)"
        infoAlign="right"
      >
        <Toggle label="Scanned PDF" disabled={off()} checked={s()?.convert.mode === "full-ocr"} onChange={(v) => saveSetting("convert", "mode", v ? "full-ocr" : "hybrid")} />
      </Setting>
      <Setting
        title="Keep page headers"
        desc="Keep running page headers and footers"
        info="By default, Sift strips repeated page headers, footers, copyright notices, and page numbers so paragraphs and tables flow uninterrupted. Turn this on if you need running headers or document revision footers preserved."
        infoDefault="Off (Strip)"
        infoAlign="right"
      >
        <Toggle label="Keep page headers" disabled={off()} checked={s()?.convert.keep_headers ?? false} onChange={(v) => saveSetting("convert", "keep_headers", v)} />
      </Setting>
      <Setting
        title="Tables"
        desc={s()?.convert.tables === "markdown" ? "Always emit Markdown pipe tables" : "HTML only when cells merge"}
        info="Auto emits clean GFM pipe tables whenever possible and falls back to compact HTML <table> only when cells span multiple rows or columns (supported by Obsidian, VS Code, and GitHub). Choose Pipe to force plain Markdown pipe tables everywhere."
        infoDefault="Auto"
        infoAlign="right"
      >
        <Seg
          label="Tables"
          disabled={off()}
          value={s()?.convert.tables === "markdown" ? "markdown" : "auto"}
          options={[
            { value: "auto", label: "Auto" },
            { value: "markdown", label: "Pipe" },
          ]}
          onChange={(v) => saveSetting("convert", "tables", v)}
        />
      </Setting>
      <Setting
        title="Image resolution"
        desc="DPI for extracted figure PNGs"
        info="Resolution used when cropping figures, plots, and diagrams into the images/ folder. 300 DPI keeps tiny schematic labels sharp for reading and zooming; lower values (150–200 DPI) reduce PNG file size."
        infoDefault="300 DPI"
        infoAlign="right"
      >
        <select
          class="input"
          aria-label="Image resolution"
          disabled={off()}
          value={String(s()?.convert.image_dpi ?? 300)}
          onChange={(e) => saveSetting("convert", "image_dpi", Number(e.currentTarget.value))}
        >
          <For each={dpis()}>
            {(d) => (
              <option value={String(d)}>
                {d} DPI
              </option>
            )}
          </For>
        </select>
      </Setting>
    </Group>
  );
}

function ThisRun(): JSX.Element {
  const folder = () => inputInfo()?.kind === "folder";
  const pageErr = () => pagesError(runOptions().pages);
  return (
    <Group title="This run">
      <Setting
        title="Pages"
        desc={pageErr() ? <span class="error-text">{pageErr()}</span> : "e.g. 1-5, 137 (blank = all)"}
        info="Convert only specific 1-based pages or ranges for this run (for example '1-5, 12, 20-'). Great for testing a single dense table or chapter before converting a 250-page manual. Not saved to defaults."
        infoDefault="All pages"
        infoAlign="right"
      >
        <input
          class="input mono"
          style={{ width: "96px" }}
          aria-label="Pages"
          placeholder="all"
          disabled={converting()}
          value={runOptions().pages}
          onInput={(e) => {
            const v = e.currentTarget.value;
            setRunOptions((o) => ({ ...o, pages: v }));
          }}
        />
      </Setting>
      <Setting
        title="Include subfolders"
        desc="Mirror subfolder tree in output"
        info="When converting a folder of PDFs, recursively convert PDFs inside nested subfolders and preserve the exact directory hierarchy in the output folder."
        infoDefault="Off"
        infoAlign="right"
        disabled={!folder()}
      >
        <Toggle label="Include subfolders" disabled={!folder() || converting()} checked={runOptions().recursive} onChange={(v) => setRunOptions((o) => ({ ...o, recursive: v }))} />
      </Setting>
      <Setting
        title="Reconvert existing"
        desc="Overwrite existing Markdown outputs"
        info="In folder mode, Sift normally skips PDFs that already have an up-to-date Markdown output folder. Turn this on to force re-conversion of every PDF in the folder."
        infoDefault="Off (Skip existing)"
        infoAlign="right"
        disabled={!folder()}
      >
        <Toggle label="Reconvert existing" disabled={!folder() || converting()} checked={runOptions().force} onChange={(v) => setRunOptions((o) => ({ ...o, force: v }))} />
      </Setting>
    </Group>
  );
}

export default function Convert(): JSX.Element {
  const onlyModelsMissing = () => setupSteps()[0] && setupSteps()[1] && setupSteps()[2] && !setupSteps()[3];
  return (
    <div class="page">
      <PageHead title="Convert" desc="Convert PDFs to Markdown with extracted images, descriptions, and a verification report. Everything runs locally." />
      <Show when={!ready()}>
        <Callout
          kind="warn"
          action={
            <button class="btn sm primary" onClick={() => setPage(onlyModelsMissing() ? "models" : "setup")}>
              {onlyModelsMissing() ? "Open Models" : "Complete setup"}
            </button>
          }
        >
          {onlyModelsMissing()
            ? "Download the missing model(s) on the Models page before converting."
            : "Sift needs llama.cpp and its models before it can convert."}
        </Callout>
      </Show>
      <div class="convert">
        <div
          class={[
            "flow",
            {
              running: converting(),
              "done-flow": job()?.state === "done",
              "failed-flow": job()?.state === "failed",
              "cancelled-flow": job()?.state === "cancelled",
            },
          ]}
        >
          <PdfCard />
          <Sifter />
          <MarkdownCard />
        </div>
        <aside class="stack" style={{ gap: "22px" }}>
          <Options />
          <ThisRun />
        </aside>
      </div>
    </div>
  );
}
