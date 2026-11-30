import { createSignal } from "solid-js";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  commands,
  events,
  inTauri,
  type AppUpdateDone,
  type AppUpdateProgress,
  type ConvertDone,
  type EngineAction,
  type EngineCheck,
  type EngineDone,
  type InstallStatus,
  type Meters,
  type EngineStatus,
  type InputInfo,
  type ModelDone,
  type ModelProgress,
  type ModelStatus,
  type Overview,
  type PreviewImage,
  type RestartSession,
  type Section,
  type ServerCommand,
  type ServerLog,
  type Settings,
  type SiftEvent,
  type UpdateCheck,
  type UpdateOutcome,
} from "./api";
import { fileName } from "./format";

/* The window's state, shared by every page: what the Rust side reports (overview, engine, models,
   settings), the running conversion and the session log. Module-level signals, one listener per
   event (ZER0's stores: the footer and the pages read the same subscription). Solid 2 batches
   writes, so nothing here reads a signal back in the frame that wrote it. */

export type Page = "setup" | "convert" | "engine" | "models" | "settings" | "logs" | "about";
export const [page, setPage] = createSignal<Page>("convert");

export const [overview, setOverview] = createSignal<Overview | null>(null);
export const [engine, setEngine] = createSignal<EngineStatus | null>(null);
export const [settings, setSettings] = createSignal<Settings | null>(null);
export const models = (): ModelStatus[] => overview()?.models ?? [];

export type GemmaModel = "e2b" | "e4b";
export const gemmaModel = (): GemmaModel => (settings()?.gemma.model === "e4b" ? "e4b" : "e2b");
export const gemmaModelId = (m: GemmaModel = gemmaModel()) => (m === "e4b" ? "gemma-4-e4b-qat" : "gemma-4-e2b-qat");
export const isGemmaModel = (id: string) => id === "gemma-4-e2b-qat" || id === "gemma-4-e4b-qat";
/** Surya 2.5, its layout model, and whichever Gemma 4 Q4 variant (E2B default or E4B) is selected. */
export const requiredModels = (): ModelStatus[] => {
  const activeGemma = gemmaModelId();
  return models().filter((m) => !isGemmaModel(m.id) || m.id === activeGemma);
};

/** The four setup steps (the Setup page, the menu count). */
export const setupSteps = () => {
  const o = overview();
  const req = requiredModels();
  return [
    !!o?.engine_dir,
    !!o?.models_dir,
    !!o?.engine_active,
    !!o && req.length > 0 && req.every((m) => m.installed),
  ];
};
export const ready = () => setupSteps().every(Boolean);

export async function refresh(): Promise<void> {
  try {
    const [o, e, s, u] = await Promise.all([
      commands.overview(),
      commands.engineStatus(),
      commands.settingsGet(),
      commands.appUpdateStatus(),
    ]);
    setOverview(o);
    setEngine(e);
    setSettings(s);
    setAppUpdateStatus(u);
  } catch (err) {
    log("error", "app", `refresh: ${err}`);
  }
  await loadServerLines();
}

/** Save one key of the settings file (the window and the command line share it). */
export async function saveSetting<S extends Section, K extends keyof Settings[S]>(section: S, key: K, value: Settings[S][K]) {
  const cur = settings();
  if (!cur) return;
  const next = { ...cur, [section]: { ...cur[section], [key]: value } } as Settings;
  setSettings(next);
  // Switching backend invalidates a cached release check from the previous backend.
  if (section === "engine" && key === "backend") {
    setCheck(null);
  }
  if (section === "updates" && key === "lane") {
    setAppUpdateCheck(null);
  }
  try {
    await commands.settingsSave(next);
  } catch (err) {
    log("error", "settings", `${String(section)}.${String(key)}: ${err}`);
  }
  void refresh();
}

// ---- the session log (the Logs page) --------------------------------------------------------

export type Level = "info" | "ok" | "warn" | "error" | "server" | "progress";
export type LogEntry = { id: number; time: string; level: Level; kind: string; text: string };
export const [logs, setLogs] = createSignal<LogEntry[]>([]);
let logId = 0;
export function log(level: Level, kind: string, text: string) {
  const d = new Date();
  const time = [d.getHours(), d.getMinutes(), d.getSeconds()].map((n) => String(n).padStart(2, "0")).join(":");
  setLogs((l) => {
    const last = l.at(-1);
    // progress lines of one stage replace each other: the log keeps the newest count
    if (level === "progress" && last?.level === "progress" && last.kind === kind) {
      return [...l.slice(0, -1), { ...last, time, text }];
    }
    return [...l.slice(-1999), { id: ++logId, time, level, kind, text }];
  });
}

// ---- model servers (the footer, the Engine page) ----------------------------------------------

export const [servers, setServers] = createSignal<Record<string, string>>({});
/** The machine's load (the footer), pushed by the app once a second while the window shows. */
export const [meters, setMeters] = createSignal<Meters | null>(null);
/** The output folder of this session's latest job: where its servers' logs are (`.sift\logs`). */
export const [lastOutput, setLastOutput] = createSignal<string | null>(null);

/** How Sift would start each model server now (read-only; nothing is started), or why it can't
 * say (no engine, no models). Refreshed with the rest by `refresh()`: a local call, no network. */
export const [serverLines, setServerLines] = createSignal<{ list: ServerCommand[]; error: string }>({ list: [], error: "" });
async function loadServerLines() {
  try {
    setServerLines({ list: await commands.serverCommands(), error: "" });
  } catch (err) {
    setServerLines({ list: [], error: String(err) });
  }
}
/** The end of a server's newest log in the latest job's output folder. */
export async function serverLog(model: string): Promise<ServerLog | null> {
  const out = lastOutput();
  if (!out) return null;
  return commands.serverLog(model, out);
}

// ---- the conversion --------------------------------------------------------------------------

export type RunOptions = { pages: string; recursive: boolean; force: boolean; output: string };
export const [input, setInput] = createSignal("");
export const [inputInfo, setInputInfo] = createSignal<InputInfo | null>(null);
export const [inputError, setInputError] = createSignal("");
export const [runOptions, setRunOptions] = createSignal<RunOptions>({ pages: "", recursive: false, force: false, output: "" });
export const [dragOver, setDragOver] = createSignal(false);

export async function chooseInput(path: string) {
  if (!converting() && job() && job()?.input !== path) {
    setJob(null);
  }
  setInput(path);
  setInputInfo(null);
  setInputError("");
  if (!path) return;
  try {
    setInputInfo(await commands.inputInfo(path));
  } catch (err) {
    setInputError(String(err));
  }
}

export type FileResult = {
  file: string;
  md: string | null;
  report: string | null;
  images: number;
  seconds: number;
  stats: Record<string, number>;
  error?: string;
  /** stopped on Cancel: nothing was written for it */
  cancelled?: boolean;
};
export type StageCount = { done: number; total: number };
export type Job = {
  kind: "pdf" | "folder";
  input: string;
  started: number;
  ended: number | null;
  state: "running" | "done" | "failed" | "cancelled";
  error: string | null;
  describe: boolean;
  llm: boolean;
  files: number;
  skipped: number;
  fileIndex: number;
  file: string;
  pages: number;
  stages: Record<string, StageCount>;
  stage: string;
  /** the whole job, 0..1, never going back */
  progress: number;
  results: FileResult[];
  preview: string;
  previewImages: PreviewImage[];
  cancelling: boolean;
};
export const [job, setJob] = createSignal<Job | null>(null);
export const converting = () => job()?.state === "running";

/** The pipeline's stages in the order they finish (docs/events.md). */
export const STAGES = ["text", "layout", "build", "surya", "refine", "describe"] as const;
/** Rough share of a file's time per stage, for the progress bar only. From one Wio run from the
 * window (2026-11-25, server-log timestamps): surya's phase about 40 % of the file, Gemma's (the
 * LLM pass, then 15 descriptions) about 53 %, text and layout the rest, smaller still in a release
 * build. An estimate: the bar never goes back and the file's end sets it to its share. */
const WEIGHT: Record<string, number> = { text: 0.02, layout: 0.08, build: 0.05, surya: 0.3, refine: 0.1, describe: 0.45 };

function fileFraction(j: Job): number {
  const expected = STAGES.filter((s) => (s === "refine" ? j.llm : s === "describe" ? j.describe : true));
  let furthest = -1;
  expected.forEach((s, i) => {
    if (j.stages[s]) furthest = i;
  });
  let sum = 0;
  let total = 0;
  expected.forEach((s, i) => {
    const w = WEIGHT[s];
    total += w;
    const st = j.stages[s];
    // a later stage has started, so this one is over; except layout while pages are being
    // built: the two run batch by batch, side by side
    const over = i < furthest && !(s === "layout" && expected[furthest] === "build");
    if (over) sum += w;
    else if (st) sum += w * (st.total > 0 ? Math.min(1, st.done / st.total) : 1);
  });
  return total ? sum / total : 0;
}

function patchJob(f: (j: Job) => Job) {
  setJob((j) => (j ? f(j) : j));
}

export async function startConvert(): Promise<void> {
  const s = settings();
  const path = input().trim();
  if (!path || !s || converting()) return;
  const info = inputInfo();
  const ro = runOptions();
  const describe = s.convert.describer !== "off";
  setJob({
    kind: info?.kind ?? "pdf",
    input: path,
    started: Date.now(),
    ended: null,
    state: "running",
    error: null,
    describe,
    llm: s.llm.enabled,
    files: info?.kind === "folder" ? 0 : 1,
    skipped: 0,
    fileIndex: 0,
    file: info?.kind === "pdf" ? path : "",
    pages: info?.kind === "pdf" ? (info.pages ?? 0) : 0,
    stages: {},
    stage: "",
    progress: 0,
    results: [],
    preview: "",
    previewImages: [],
    cancelling: false,
  });
  log("info", "convert", `Converting ${path}`);
  try {
    await commands.startConvert({
      input: path,
      output: ro.output || null,
      pages: ro.pages.trim() || null,
      recursive: ro.recursive,
      force: ro.force,
      describer: describe ? "gemma" : "off",
      llm: s.llm.enabled,
      llm_reasoning: s.llm.reasoning,
      llm_headings: s.llm.headings,
      llm_table_merge: s.llm.table_merge,
      gemma_reasoning: s.gemma.reasoning,
      figure_ocr: s.describe.figure_ocr,
      mode: s.convert.mode,
      tables: s.convert.tables,
      keep_headers: s.convert.keep_headers,
      image_dpi: s.convert.image_dpi,
    });
  } catch (err) {
    patchJob((j) => ({ ...j, state: "failed", error: String(err), ended: Date.now() }));
    log("error", "convert", String(err));
  }
}

export async function cancelConvert(): Promise<void> {
  if (await commands.cancelConvert()) {
    patchJob((j) => ({ ...j, cancelling: true }));
    log("warn", "convert", "Cancelling: stopping queued work, then shutting down model servers.");
  }
}

export function clearJob() {
  if (!converting()) setJob(null);
}

async function loadPreview(md: string) {
  try {
    const bundle = await commands.mdPreview(md, 24_000);
    patchJob((j) => ({ ...j, preview: bundle.text, previewImages: bundle.images }));
  } catch {
    /* the result card shows the file without its first lines */
  }
}

function onSiftEvent(d: SiftEvent) {
  switch (d.type) {
    case "job_start":
      patchJob((j) => ({ ...j, files: d.files ?? j.files, skipped: d.skipped ?? 0 }));
      if (d.output) setLastOutput(d.output);
      log(
        "info",
        "job",
        `${d.files ?? 0} PDF(s) to convert${d.skipped ? `, ${d.skipped} already up to date` : ""} -> ${d.output ?? ""}${d.engine ? ` (llama.cpp ${d.engine})` : ""}`,
      );
      break;
    case "file_start":
      patchJob((j) => ({ ...j, fileIndex: d.index ?? 0, files: d.total ?? j.files, file: d.file ?? "", pages: d.pages ?? 0, stages: {}, stage: "" }));
      log("info", "file", `${(d.index ?? 0) + 1}/${d.total ?? 1}: ${fileName(d.file ?? "")} (${d.pages ?? "?"} pages)`);
      break;
    case "stage":
      patchJob((j) => {
        // after Cancel the remaining requests fail at once: the counts stay where the work was
        if (j.cancelling) return j;
        const stages = { ...j.stages, [d.name ?? "?"]: { done: d.done ?? 0, total: d.total ?? 0 } };
        const next = { ...j, stages, stage: d.name ?? j.stage };
        const p = (j.fileIndex + fileFraction(next)) / Math.max(1, j.files);
        return { ...next, progress: Math.max(j.progress, Math.min(0.995, p)) };
      });
      log("progress", `stage:${d.name}`, `${d.name} ${d.done}/${d.total}  ${fileName(d.file ?? "")}`);
      break;
    case "server":
      setServers((s) => ({ ...s, [d.model ?? "?"]: d.state ?? "" }));
      log("server", d.model ?? "server", `${d.state}${d.seconds ? ` (${d.seconds.toFixed(1)} s)` : ""}`);
      break;
    case "file_done": {
      const r: FileResult = { file: d.file ?? "", md: d.md ?? null, report: d.report ?? null, images: d.images ?? 0, seconds: d.seconds ?? 0, stats: d.stats ?? {} };
      patchJob((j) => ({ ...j, results: [...j.results, r], progress: Math.max(j.progress, (j.fileIndex + 1) / Math.max(1, j.files)) }));
      log("ok", "done", `${fileName(r.md ?? r.file)} in ${r.seconds.toFixed(1)} s${r.images ? `, ${r.images} images` : ""}${r.report ? ", report written" : ""}`);
      if (r.md) void loadPreview(r.md);
      break;
    }
    case "file_error": {
      const error = d.cancelled ? "Cancelled (nothing written)" : (d.error ?? "Failed");
      patchJob((j) => ({ ...j, results: [...j.results, { file: d.file ?? "", md: null, report: null, images: 0, seconds: 0, stats: {}, error, cancelled: !!d.cancelled }] }));
      if (d.cancelled) log("warn", "cancelled", `${fileName(d.file ?? "")}: nothing written; any earlier Markdown was left untouched`);
      else log("error", "failed", `${fileName(d.file ?? "")}: ${d.error ?? ""}`);
      break;
    }
    case "job_done":
      log("info", "job", `Finished: ${d.ok ?? 0} converted, ${d.failed ?? 0} failed, ${d.skipped ?? 0} up to date (${(d.seconds ?? 0).toFixed(1)} s)`);
      break;
    case "warning":
      log("warn", "warning", d.message ?? "");
      break;
    case "log":
      log("info", "log", d.message ?? "");
      break;
    default:
      log("info", d.type, JSON.stringify(d));
  }
}

function onSiftDone(e: ConvertDone) {
  patchJob((j) => ({
    ...j,
    state: e.cancelled ? "cancelled" : e.ok ? "done" : "failed",
    error: e.error ?? (e.ok || e.cancelled ? null : j.results.find((r) => r.error)?.error ?? "A file failed (check Logs for details)."),
    ended: Date.now(),
    progress: e.ok ? 1 : j.progress,
    cancelling: false,
  }));
  log(e.cancelled ? "warn" : e.ok ? "ok" : "error", "convert", e.cancelled ? "Cancelled." : e.ok ? "Finished." : `Stopped: ${e.error ?? "A file failed."}`);
}

// ---- the engine (llama.cpp) ---------------------------------------------------------------------

export const [check, setCheck] = createSignal<EngineCheck | null>(null);
export const [checking, setChecking] = createSignal(false);
export const [engineBusy, setEngineBusy] = createSignal(false);
export const [engineLog, setEngineLog] = createSignal<string[]>([]);
export const [download, setDownload] = createSignal<{ done: number; total: number } | null>(null);
export const updateAvailable = () => !!check()?.update_available;

function engineLine(s: string) {
  setEngineLog((l) => [...l.slice(-400), s]);
  log("info", "engine", s);
}

/** Reconcile an existing release check locally against the newly active build (0 ms UI update,
 * no network call needed for local Use / Rollback actions). */
function reconcileCheckWithActive(active: string | null) {
  setCheck((c) => (c ? { ...c, active, update_available: active !== c.newest } : null));
}

/** Read GitHub's release list (no download): only from a button, at start-up when turned on,
 * or right after an engine install/update completes to verify whether a newer release arrived. */
export async function checkEngine(opts?: { quiet?: boolean }) {
  if (checking()) return;
  setChecking(true);
  try {
    setCheck(await commands.engineCheck());
  } catch (err) {
    if (opts?.quiet) log("warn", "engine", `Post-update check skipped: ${err}`);
    else engineLine(`Check failed: ${err}`);
  }
  setChecking(false);
}

export async function installEngine(tag?: string) {
  setEngineBusy(true);
  setEngineLog([]);
  try {
    await commands.engineInstall(tag ?? null);
  } catch (err) {
    setEngineBusy(false);
    engineLine(String(err));
  }
}

export async function engineAction(action: EngineAction, build?: string) {
  setEngineBusy(true);
  try {
    await commands.engineAction(action, build ?? null);
  } catch (err) {
    setEngineBusy(false);
    engineLine(String(err));
  }
}

// ---- Sift self-updates -------------------------------------------------------------------------

export const [appUpdateStatus, setAppUpdateStatus] = createSignal<InstallStatus | null>(null);
export const [appUpdateCheck, setAppUpdateCheck] = createSignal<UpdateCheck | null>(null);
export const [appUpdateChecking, setAppUpdateChecking] = createSignal(false);
export const [appUpdateDownloading, setAppUpdateDownloading] = createSignal(false);
export const [appUpdateProgress, setAppUpdateProgress] = createSignal<AppUpdateProgress | null>(null);
export const [appUpdateError, setAppUpdateError] = createSignal<string | null>(null);
export const [appUpdateOutcome, setAppUpdateOutcome] = createSignal<UpdateOutcome | null>(null);
export const [appUpdateInstalling, setAppUpdateInstalling] = createSignal(false);
let installAfterStage = false;

export const appUpdateAvailable = () => !!appUpdateCheck()?.update_available;
export const appUpdateStaged = () => {
  const staged = appUpdateStatus()?.staged_version;
  if (staged) return staged;
  const c = appUpdateCheck();
  return c?.already_staged ? c.latest_version : null;
};

export function dismissUpdateOutcome() {
  setAppUpdateOutcome(null);
}

function currentRestartSession(): RestartSession {
  const ro = runOptions();
  return {
    page: page(),
    input: input(),
    pages: ro.pages,
    recursive: ro.recursive,
    force: ro.force,
    output: ro.output,
  };
}

export async function checkAppUpdate(opts?: { quiet?: boolean; autoDownload?: boolean }) {
  if (appUpdateChecking()) return;
  setAppUpdateChecking(true);
  setAppUpdateError(null);
  try {
    const c = await commands.appUpdateCheck();
    setAppUpdateCheck(c);
    if (opts?.autoDownload && c.update_available && c.can_self_update && !c.already_staged && !appUpdateDownloading()) {
      void downloadAppUpdate();
    }
  } catch (err) {
    if (opts?.quiet) log("warn", "update", `Startup update check skipped: ${err}`);
    else {
      setAppUpdateError(String(err));
      log("error", "update", `Check failed: ${err}`);
    }
  }
  setAppUpdateChecking(false);
}

export async function downloadAppUpdate() {
  if (appUpdateDownloading()) return;
  setAppUpdateDownloading(true);
  setAppUpdateError(null);
  setAppUpdateProgress({ phase: "downloading", done: 0, total: appUpdateCheck()?.download_size ?? 0 });
  try {
    await commands.appUpdateDownload();
  } catch (err) {
    setAppUpdateDownloading(false);
    setAppUpdateProgress(null);
    installAfterStage = false;
    setAppUpdateError(String(err));
    log("error", "update", String(err));
  }
}

export async function installAppUpdate() {
  if (appUpdateInstalling()) return;
  setAppUpdateInstalling(true);
  setAppUpdateError(null);
  try {
    await commands.appUpdateInstall(currentRestartSession());
  } catch (err) {
    setAppUpdateInstalling(false);
    setAppUpdateError(String(err));
    log("error", "update", String(err));
  }
}

export async function oneClickAppUpdate() {
  if (appUpdateStaged()) {
    await installAppUpdate();
    return;
  }
  installAfterStage = true;
  await downloadAppUpdate();
}

export async function rollbackAppUpdate() {
  if (appUpdateInstalling()) return;
  setAppUpdateInstalling(true);
  setAppUpdateError(null);
  try {
    await commands.appUpdateRollback(currentRestartSession());
  } catch (err) {
    setAppUpdateInstalling(false);
    setAppUpdateError(String(err));
    log("error", "update", String(err));
  }
}

function onAppUpdateDone(e: AppUpdateDone) {
  setAppUpdateDownloading(false);
  setAppUpdateProgress(null);
  const autoInstall = installAfterStage;
  installAfterStage = false;
  if (!e.ok) {
    setAppUpdateError(e.error ?? "Update download failed.");
    log("error", "update", e.error ?? "Update download failed.");
    return;
  }
  log("ok", "update", `Sift v${e.version ?? ""} downloaded, verified (SHA-256), and ready to install.`);
  setAppUpdateCheck((c) => (c ? { ...c, already_staged: true } : c));
  void refresh().then(() => {
    if (autoInstall && !converting() && !engineBusy() && !anyModelDownloading()) {
      void installAppUpdate();
    }
  });
}

// ---- the models ---------------------------------------------------------------------------------

export const [modelProgress, setModelProgress] = createSignal<Record<string, ModelProgress>>({});
export const [downloadingModels, setDownloadingModels] = createSignal<Record<string, boolean>>({});
export const [verifyingModel, setVerifyingModel] = createSignal<Record<string, boolean>>({});
export const [modelNote, setModelNote] = createSignal<Record<string, { text: string; level: Level }>>({});
export const anyModelDownloading = () =>
  Object.values(downloadingModels()).some(Boolean) || Object.keys(modelProgress()).length > 0;
const note = (id: string, text: string, level: Level = "info") => setModelNote((n) => ({ ...n, [id]: { text, level } }));

export async function downloadModel(id: string) {
  const ids = id === "all" ? requiredModels().filter((m) => !m.installed).map((m) => m.id) : [id];
  if (ids.length === 0) return;
  setDownloadingModels((d) => {
    const next = { ...d };
    for (const m of ids) next[m] = true;
    return next;
  });
  for (const m of ids) note(m, "Waiting to start...");
  try {
    await commands.modelDownload(id);
  } catch (err) {
    setDownloadingModels((d) => {
      const next = { ...d };
      for (const m of ids) delete next[m];
      return next;
    });
    for (const m of ids) note(m, String(err), "error");
  }
}

export async function verifyModel(id: string) {
  setVerifyingModel((v) => ({ ...v, [id]: true }));
  note(id, "Verifying SHA-256 checksums...");
  try {
    const r = await commands.modelVerify(id);
    const bad = r.filter((x) => !x.ok).map((x) => x.file);
    note(id, bad.length ? `Missing or corrupted: ${bad.join(", ")}` : "All files verified (SHA-256)", bad.length ? "error" : "ok");
  } catch (err) {
    note(id, String(err), "error");
  } finally {
    setVerifyingModel((v) => {
      const { [id]: _gone, ...rest } = v;
      return rest;
    });
  }
}

export async function deleteModel(id: string) {
  try {
    await commands.modelDelete(id);
    note(id, "Deleted");
  } catch (err) {
    note(id, String(err), "error");
  }
  void refresh();
}

export const [revisions, setRevisions] = createSignal<Record<string, string>>({});
export const [checkingRevisions, setCheckingRevisions] = createSignal(false);
export async function checkRevisions() {
  setCheckingRevisions(true);
  try {
    const r = await commands.modelsCheck();
    setRevisions(
      Object.fromEntries(
        r.map((x) => [
          x.id,
          x.upstream == null
            ? "Could not check upstream revision"
            : x.upstream === x.pinned
              ? "Up to date with upstream"
              : `Newer upstream revision: ${x.upstream.slice(0, 8)} (requires testing before adopting)`,
        ]),
      ),
    );
  } catch (err) {
    log("error", "models", `Revision check failed: ${err}`);
  }
  setCheckingRevisions(false);
}

// ---- folders, files ----------------------------------------------------------------------------

export async function pickFolder(title: string): Promise<string | null> {
  return commands.pickFolder(title);
}
export async function pickPdf(): Promise<string | null> {
  return commands.pickPdf();
}
export function openPath(path: string) {
  commands.openPath(path).catch((err) => log("error", "open", String(err)));
}
export function revealPath(path: string) {
  commands.revealPath(path).catch((err) => log("error", "open", String(err)));
}
export function openUrl(url: string) {
  commands.openUrl(url).catch((err) => log("error", "open", String(err)));
}

// ---- appearance ----------------------------------------------------------------------------------

export type Theme = "system" | "dark" | "light";
const readPref = (k: string) => {
  try {
    return localStorage.getItem(`sift.${k}`);
  } catch {
    return null;
  }
};
const writePref = (k: string, v: string) => {
  try {
    localStorage.setItem(`sift.${k}`, v);
  } catch {
    /* a window without storage keeps the choice for this session only */
  }
};
const savedTheme = readPref("theme");
export const [theme, setThemeSignal] = createSignal<Theme>(savedTheme === "dark" || savedTheme === "light" ? savedTheme : "system");
function applyTheme(t: Theme) {
  if (t === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = t;
}
export function setTheme(t: Theme) {
  setThemeSignal(t);
  writePref("theme", t);
  applyTheme(t);
}
applyTheme(theme());

/** Motion: `system` follows Windows' "Animation effects" (reduced, not removed, when they are
 * off), `on` plays every animation, `off` none. */
export type Motion = "system" | "on" | "off";
const savedMotion = readPref("motion");
export const [motion, setMotionSignal] = createSignal<Motion>(savedMotion === "on" || savedMotion === "off" ? savedMotion : "system");
function applyMotion(m: Motion) {
  if (m === "system") delete document.documentElement.dataset.motion;
  else document.documentElement.dataset.motion = m;
}
export function setMotion(m: Motion) {
  setMotionSignal(m);
  writePref("motion", m);
  applyMotion(m);
}
applyMotion(motion());
/** What Windows asks for right now (shown next to the Motion setting). */
export const systemReducesMotion = () => typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;

export const [collapsed, setCollapsedSignal] = createSignal(readPref("sidebar") === "collapsed");
export function setSidebarCollapsed(v: boolean) {
  setCollapsedSignal(v);
  writePref("sidebar", v ? "collapsed" : "open");
}
export const toggleSidebar = () => setSidebarCollapsed(!collapsed());

// ---- start-up --------------------------------------------------------------------------------------

function onEngineDone(e: EngineDone) {
  setEngineBusy(false);
  setDownload(null);
  engineLine(e.ok ? (e.message ?? "Engine is ready.") : `Engine unchanged: ${e.error}`);
  void refresh().then(() => {
    if (!e.ok) return;
    // Immediately reflect the newly active build in any cached check (clears stale "Update available").
    reconcileCheckWithActive(engine()?.active ?? null);
    // After an install/update download completes, silently re-check GitHub in case a newer build
    // was published while downloading.
    if (e.build) {
      void checkEngine({ quiet: true });
    }
  });
}

function onModelDone(e: ModelDone) {
  setModelProgress((m) => {
    const { [e.id]: _gone, ...rest } = m;
    return rest;
  });
  setDownloadingModels((d) => {
    const { [e.id]: _gone, ...rest } = d;
    return rest;
  });
  note(e.id, e.ok ? "Downloaded and verified" : `Download failed: ${e.error}`, e.ok ? "ok" : "error");
  log(e.ok ? "ok" : "error", "models", `${e.id}: ${e.ok ? "Ready" : e.error}`);
  void refresh();
}

/** Listen to every event, then load the state. In the browser preview the mock answers the
 * commands and sends the events (Tauri's IPC mock), so it is installed before anything calls. */
export async function start(): Promise<void> {
  if (import.meta.env.DEV && !inTauri) (await import("./mock")).installMocks();
  // `sift-event` is JSON on the Rust side; its documented shape is SiftEvent (docs/events.md)
  void events.siftEvent.listen((e) => onSiftEvent(e.payload as SiftEvent));
  void events.siftDone.listen((e) => onSiftDone(e.payload));
  void events.meters.listen((e) => setMeters(e.payload));
  void events.engineLog.listen((e) => engineLine(e.payload.message));
  void events.engineProgress.listen((e) => setDownload(e.payload));
  void events.engineDone.listen((e) => onEngineDone(e.payload));
  void events.engineCheck.listen((e) => setCheck(e.payload));
  void events.modelProgress.listen((e) => setModelProgress((m) => ({ ...m, [e.payload.id]: e.payload })));
  void events.modelDone.listen((e) => onModelDone(e.payload));
  void events.appUpdateCheck.listen((e) => setAppUpdateCheck(e.payload));
  void events.appUpdateProgress.listen((e) => setAppUpdateProgress(e.payload));
  void events.appUpdateDone.listen((e) => onAppUpdateDone(e.payload));

  // a PDF or a folder dropped anywhere on the window goes to the Convert page
  if (inTauri) {
    void getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "enter" || p.type === "over") setDragOver(true);
      else setDragOver(false);
      if (p.type === "drop" && p.paths.length && !converting()) {
        void chooseInput(p.paths[0]);
        setPage("convert");
      }
    });
  }

  void commands.takeUpdateOutcome().then((outcome) => {
    if (!outcome) return;
    setAppUpdateOutcome(outcome);
    log(outcome.ok ? "ok" : "warn", "update", outcome.message);
  }, () => {});

  const sessionPromise = commands.takeRestartSession().catch(() => null);

  void refresh().then(async () => {
    const o = overview();
    const sess = await sessionPromise;
    if (sess) {
      const validPages: Page[] = ["setup", "convert", "engine", "models", "settings", "logs", "about"];
      if (validPages.includes(sess.page as Page)) setPage(sess.page as Page);
      setRunOptions({ pages: sess.pages, recursive: sess.recursive, force: sess.force, output: sess.output });
      if (sess.input) void chooseInput(sess.input);
    } else if (!ready()) {
      setPage("setup");
    }
    // Opt-in startup update checks run after listeners are mounted so results are never lost.
    if (o?.check_at_startup && o.engine_dir && !check() && !checking()) {
      void checkEngine();
    }
    if (o?.app_check_at_startup && !appUpdateCheck() && !appUpdateChecking()) {
      void checkAppUpdate({ quiet: true, autoDownload: o.app_download_in_background });
    }
  });
  if (import.meta.env.DEV && !inTauri) {
    void import("./mock").then((m) => m.runDemo({ chooseInput, startConvert, setPage, setSidebarCollapsed }));
  }
}
