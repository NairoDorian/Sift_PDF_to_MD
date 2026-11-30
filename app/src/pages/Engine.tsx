import type { JSX } from "@solidjs/web";
import { createEffect, createSignal, For, Show } from "solid-js";
import { Icon } from "../components/Icon";
import { Callout, ConfirmButton, FolderSetting, Group, PageHead, Progress, ServerDot, Setting, Toggle } from "../components/ui";
import type { ServerCommand } from "../lib/api";
import { mb, plural } from "../lib/format";
import {
  anyModelDownloading,
  check,
  checkEngine,
  checking,
  converting,
  download,
  engine,
  engineAction,
  engineBusy,
  engineLog,
  gemmaModel,
  installEngine,
  lastOutput,
  openPath,
  saveSetting,
  serverLines,
  serverLog,
  servers,
  settings,
} from "../lib/store";

/* The llama.cpp engine (ZER0's LlamaSettings page): official ggml-org builds only. GitHub's
   release list is read when the user presses Check (or at start-up, when that is turned on);
   nothing downloads before Install or Update. */

const SERVER_INFO: [string, string, () => string][] = [
  ["surya", "Surya", () => "Surya 2.5 — starts on the first table, formula, or scanned page"],
  ["gemma", "Gemma", () => `Gemma 4 ${gemmaModel().toUpperCase()} (Q4) — starts on the first image description or LLM pass`],
];

/** One model server: its state, and on demand the command Sift starts it with (read-only) and the
 * end of its log (refreshed every 2 s while it runs and the panel is open). */
function ServerRow(props: { id: string; label: string; desc: string; command?: ServerCommand; commandError: string }): JSX.Element {
  const [open, setOpen] = createSignal<"" | "command" | "log">("");
  const [log, setLog] = createSignal<{ file: string | null; lines: string[] } | null>(null);
  const [copied, setCopied] = createSignal(false);
  const state = () => servers()[props.id];
  const live = () => state() === "starting" || state() === "ready";
  const load = async () => {
    try {
      setLog(await serverLog(props.id));
    } catch {
      setLog({ file: null, lines: [] });
    }
  };
  createEffect(
    () => [open(), live()] as const,
    ([panel, running]) => {
      if (panel !== "log") return;
      void load();
      if (!running) return;
      const t = setInterval(() => void load(), 2000);
      return () => clearInterval(t);
    },
  );
  const commandText = () =>
    (props.command?.args ?? [])
      .map((a, i, all) => (i === all.length - 1 && a === "0" ? "<free port>" : /\s/.test(a) ? `"${a}"` : a))
      .join(" ");
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(commandText());
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      /* ignore clipboard denial */
    }
  };
  const toggle = (p: "command" | "log") => setOpen(open() === p ? "" : p);
  // a log reads from the bottom: keep its newest lines in view after each refresh
  let logBox: HTMLPreElement | undefined;
  createEffect(
    () => log(),
    () => {
      if (logBox) logBox.scrollTop = logBox.scrollHeight;
    },
  );
  return (
    <div>
      <Setting
        title={
          <span class="row" style={{ gap: "8px" }}>
            <ServerDot state={state()} />
            {props.label}
          </span>
        }
        desc={props.desc}
      >
        <button class="btn sm ghost" aria-pressed={open() === "command" ? "true" : "false"} onClick={() => toggle("command")}>
          Command
        </button>
        <button class="btn sm ghost" aria-pressed={open() === "log" ? "true" : "false"} onClick={() => toggle("log")}>
          Log
        </button>
        <span class="badge">{state() ?? "stopped"}</span>
      </Setting>
      <Show when={open() === "command"}>
        <div class="server-panel">
          <Show when={props.command} fallback={<p class="small muted">Unavailable: {props.commandError || "install the engine and models first"}.</p>}>
            <pre class="console">{commandText()}</pre>
            <div class="row">
              <span class="small muted">Exact launch command for the active build and settings (read-only).</span>
              <span class="spacer" />
              <button class="btn sm" onClick={() => void copy()}>
                <Icon name={copied() ? "check" : "copy"} size={13} /> {copied() ? "Copied" : "Copy"}
              </button>
            </div>
          </Show>
        </div>
      </Show>
      <Show when={open() === "log"}>
        <div class="server-panel">
          <pre class="console" ref={(el) => (logBox = el)}>
            {log()?.lines.length ? log()!.lines.join("\n") : lastOutput() ? "No log for this server in the latest run." : "No server has run in this session yet."}
          </pre>
          <Show when={log()?.file}>
            <div class="row">
              <span class="path ellipsis" style={{ flex: "1" }} title={log()?.file ?? ""}>
                {log()?.file}
              </span>
              <button class="btn sm ghost icon" title="Open log file" onClick={() => openPath(log()?.file ?? "")}>
                <Icon name="external" size={13} />
              </button>
            </div>
          </Show>
        </div>
      </Show>
    </div>
  );
}

export default function Engine(): JSX.Element {
  const e = () => engine();
  const isMac = () => e()?.platform === "macos";
  const busy = () => engineBusy() || converting() || anyModelDownloading();
  const backendMismatch = () => {
    const a = e()?.active;
    const b = e()?.backend;
    return !!a && !!b && b !== "auto" && !a.endsWith(`-${b}`);
  };
  const backends = () => {
    const b = isMac() ? ["metal", "auto"] : ["cuda-13.5", "vulkan", "cpu", "auto"];
    const newer = check()?.newer_cuda;
    const cur = e()?.backend;
    return [...new Set([...(newer ? [newer] : []), ...b, ...(cur ? [cur] : [])])];
  };
  return (
    <div class="page">
      <PageHead
        title="Engine"
        desc="Official ggml-org/llama.cpp builds only. Sift checks GitHub only when you click Check now (or at startup if enabled), and never downloads automatically."
      />

      <div class="box">
        <div class="stats four">
          <div>
            <div class="stat-label">Active build</div>
            <div class="stat-value">{e()?.active ?? "None"}</div>
          </div>
          <div>
            <div class="stat-label">Version</div>
            <div class="stat-value ellipsis" title={e()?.version ?? ""}>
              {e()?.version?.replace(/^version:\s*/, "") ?? "-"}
            </div>
          </div>
          <div>
            <div class="stat-label">Backend</div>
            <div class="stat-value">{e()?.backend ?? "-"}</div>
          </div>
          <div>
            <div class="stat-label">GPU (detected)</div>
            <div class="stat-value">
              {e()?.detected ?? "-"}
              <Show when={e()?.driver_cuda}>
                <span class="muted small"> · CUDA {e()?.driver_cuda}</span>
              </Show>
            </div>
          </div>
        </div>
      </div>

      <Group
        title="Updates"
        aside={
          <button class="btn sm" disabled={checking()} onClick={() => void checkEngine()}>
            <Show when={checking()} fallback={<Icon name="refresh" size={13} />}>
              <span class="spinner" />
            </Show>
            Check now
          </button>
        }
      >
        <Setting
          title="Latest official build"
          desc={
            <Show when={check()} fallback={checking() ? "Checking GitHub releases..." : backendMismatch() ? `Active build uses a different backend — click Install or Check now for ${e()?.backend}.` : "Not checked yet."}>
              {(c) => (
                <span>
                  <span class="mono">{c().newest}</span> · {c().published} · {mb(c().size)} ·{" "}
                  <span class={c().update_available ? "accent-text" : "ok-text"}>{c().update_available ? "Update available" : "Up to date"}</span>
                  <Show when={checking()}>
                    <span class="muted"> · Checking for newer builds...</span>
                  </Show>
                </span>
              )}
            </Show>
          }
        >
          <Show when={!e()?.active || check()?.update_available || backendMismatch()}>
            <button class="btn primary" disabled={busy() || !e() || !settings()?.folders.engine_dir} onClick={() => void installEngine()}>
              <Icon name="download" size={14} /> {!e()?.active || backendMismatch() ? "Install" : "Update"}
            </button>
          </Show>
        </Setting>
        <Show when={check()?.newer_cuda}>
          <div class="setting compact">
            <span class="small warn-text">Official builds now offer {check()?.newer_cuda} — select it under Backend below to switch (Sift never switches automatically).</span>
          </div>
        </Show>
        <Show when={download()}>
          {(d) => (
            <div class="setting stacked" style={{ display: "flex", "flex-direction": "column", "align-items": "stretch", gap: "6px" }}>
              <div class="row small">
                <span>Downloading</span>
                <span class="spacer" />
                <span class="mono muted">
                  {mb(d().done)} / {mb(d().total)}
                </span>
              </div>
              <Progress value={d().done} max={d().total} />
            </div>
          )}
        </Show>
        <Setting
          title="Check at startup"
          desc="Show an indicator on Engine in the sidebar when a newer build is available"
          info="Checks official ggml-org/llama.cpp GitHub Releases once on launch and shows a dot on the Engine tab when a newer build exists. Never downloads automatically."
          infoDefault="Off"
        >
          <Toggle label="Check at startup" checked={settings()?.engine.check_at_startup ?? false} onChange={(v) => saveSetting("engine", "check_at_startup", v)} />
        </Setting>
      </Group>

      <div class="two-col">
        <Group title="Build">
          <Setting
            title="Backend"
            desc={`Detected: ${e()?.detected ?? "-"}${e()?.driver_cuda ? ` (NVIDIA driver supports CUDA ${e()?.driver_cuda})` : ""}`}
            info="Selects which official llama.cpp release archive to install: CUDA 13.5 for NVIDIA GPUs (fastest), Vulkan for AMD/Intel/mixed GPUs, Metal on Apple Silicon, or CPU fallback. Sift never switches your CUDA version on its own."
            infoDefault={isMac() ? "metal" : "cuda-13.5"}
          >
            <select
              class="input"
              aria-label="Backend"
              disabled={busy()}
              value={e()?.backend ?? (isMac() ? "metal" : "cuda-13.5")}
              onChange={(x) => saveSetting("engine", "backend", x.currentTarget.value)}
            >
              <For each={backends()}>
                {(b) => <option value={b}>{b}</option>}
              </For>
            </select>
          </Setting>
          <Show when={!isMac()}>
            <Setting
              title="CUDA runtime"
              desc={e()?.toolkit ? `Using installed CUDA toolkit (${e()?.toolkit})` : "No local CUDA toolkit detected — the official runtime package will be downloaded with the build"}
              info="Auto reuses a matching local CUDA toolkit when present and downloads llama.cpp's official cudart runtime zip otherwise. Turn Always bundle on to make each engine build self-contained even if you uninstall the system CUDA toolkit."
              infoDefault="Auto"
            >
              <span class="small muted">Always bundle</span>
              <Toggle label="Always bundle CUDA runtime" disabled={busy()} checked={e()?.include_cudart === "always"} onChange={(v) => saveSetting("engine", "include_cudart", v ? "always" : "auto")} />
            </Setting>
          </Show>
          <FolderSetting kind="engine" title="Engine folder" />
        </Group>

        <Group title="Model servers">
          <For each={SERVER_INFO}>
            {([id, label, desc]) => <ServerRow id={id} label={label} desc={desc()} command={serverLines().list.find((c) => c.model === id)} commandError={serverLines().error} />}
          </For>
          <div class="setting compact">
            <span class="small muted">Model servers stop automatically when idle and always close when Sift exits.</span>
          </div>
        </Group>
      </div>

      <Group title="Installed builds" aside={<span class="small muted">{plural(e()?.builds.length ?? 0, "build")} installed</span>}>
        <Show when={e()?.builds.length} fallback={<div class="setting"><span class="muted">No build installed yet.</span></div>}>
          <table class="list">
            <thead>
              <tr>
                <th>Build</th>
                <th>Size</th>
                <Show when={!isMac()}>
                  <th>Bundled CUDA runtime</th>
                </Show>
                <th />
                <th />
              </tr>
            </thead>
            <tbody>
              <For each={e()?.builds ?? []} keyed={(b) => b.name}>
                {(b) => (
                  <tr>
                    <td class="mono">{b().name}</td>
                    <td class="mono">{b().size_mb} MB</td>
                    <Show when={!isMac()}>
                      <td class="mono">
                        {b().cuda_runtime_mb ? `${b().cuda_runtime_mb} MB` : "-"}
                        <Show when={b().cuda_runtime_mb && e()?.toolkit}>
                          <button class="btn sm ghost" style={{ "margin-left": "6px" }} disabled={busy()} onClick={() => void engineAction("remove_runtime", b().name)}>
                            Remove
                          </button>
                        </Show>
                      </td>
                    </Show>
                    <td>
                      <Show when={b().active} fallback={<Show when={b().previous}><span class="badge">Previous</span></Show>}>
                        <span class="badge ok">Active</span>
                      </Show>
                    </td>
                    <td class="actions">
                      <Show when={!b().active}>
                        <button class="btn sm" disabled={busy()} onClick={() => void engineAction("use", b().name)}>
                          Use
                        </button>
                      </Show>
                      <Show when={b().previous}>
                        <button class="btn sm" disabled={busy()} onClick={() => void engineAction("rollback")}>
                          <Icon name="rollback" size={13} /> Roll back
                        </button>
                      </Show>
                      <Show when={!b().active && !b().previous}>
                        <ConfirmButton label="Delete" confirm="Delete this build?" disabled={busy()} onConfirm={() => void engineAction("remove", b().name)} />
                      </Show>
                    </td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </Show>
      </Group>

      <Show when={engineLog().length}>
        <Group title="Activity">
          <pre class="console">{engineLog().join("\n")}</pre>
        </Group>
      </Show>
      <Show when={!e()?.active && !settings()?.folders.engine_dir}>
        <Callout kind="warn">Choose an engine folder first. Sift only installs llama.cpp into a folder you select.</Callout>
      </Show>
    </div>
  );
}
