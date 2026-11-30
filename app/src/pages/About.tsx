import type { JSX } from "@solidjs/web";
import { createSignal, For, onSettled, Show } from "solid-js";
import { BrandMark } from "../components/Brand";
import { Icon } from "../components/Icon";
import { Group, PageHead, Setting } from "../components/ui";
import { commands, type AboutInfo, type DoctorReport } from "../lib/api";
import { engine, openUrl, setPage } from "../lib/store";

const REPO = "https://github.com/NairoDorian/Sift_PDF_to_MD";

const CREDITS: [string, string, string][] = [
  ["Surya 2.5 and its layout model", "Datalab", "Code ported under Apache-2.0; weights under Datalab's modified OpenRAIL-M"],
  ["Gemma 4 (E2B & E4B)", "Google (Unsloth's QAT Q4 GGUF)", "Gemma terms of use"],
  ["llama.cpp", "ggml-org", "MIT; official release builds, downloaded on request and never bundled"],
  ["marker, pdftext, RF-DETR", "Datalab, Roboflow", "Apache-2.0 (rules and code ported to Rust)"],
  ["PDFium", "The PDFium Authors; built by pdfium-binaries (Benoit Blanchon)", "BSD-3-Clause and MIT; third-party components keep their own licenses"],
  ["ZER0 / Handy", "CJ Pais", "MIT (app shell, Job Object pattern, and llama.cpp engine manager)"],
  ["Pillow LANCZOS resampling", "Secret Labs AB, F. Lundh, J. A. Clark", "MIT-CMU"],
];

export default function About(): JSX.Element {
  const [info, setInfo] = createSignal<AboutInfo | null>(null);
  const [doctor, setDoctor] = createSignal<DoctorReport | null>(null);
  const [checkingDrivers, setCheckingDrivers] = createSignal(false);
  const [doctorError, setDoctorError] = createSignal<string | null>(null);

  onSettled(() => {
    commands.aboutInfo().then(setInfo, () => setInfo(null));
    // Offline local health check only — never touches the network on page open.
    commands.doctorCheck(false).then(setDoctor, () => setDoctor(null));
  });

  const checkDriversOnline = async () => {
    if (checkingDrivers()) return;
    setCheckingDrivers(true);
    setDoctorError(null);
    try {
      setDoctor(await commands.doctorCheck(true));
    } catch (err) {
      setDoctorError(String(err));
    }
    setCheckingDrivers(false);
  };

  return (
    <div class="page">
      <PageHead title="About" />
      <div class="panel hero">
        <BrandMark size={64} />
        <div class="stack" style={{ gap: "4px" }}>
          <div class="row" style={{ gap: "10px", "align-items": "baseline", "flex-wrap": "wrap" }}>
            <span class="wordmark">Sift</span>
            <span class="badge accent">{info()?.version ?? ""}</span>
            <Show when={info()?.short_commit}>
              <span class="mono small muted">{info()!.short_commit}</span>
            </Show>
            <Show when={info()?.lane}>
              <span class="badge">{info()!.lane === "release" ? "release" : "dev"}</span>
            </Show>
          </div>
          <span class="muted">PDFs to Markdown you can trust: every value checked against the PDF itself, every image kept and described, everything local. No account, no API key, no telemetry.</span>
        </div>
        <span class="spacer" />
        <div class="row" style={{ gap: "8px", "flex-shrink": "0" }}>
          <button class="btn" onClick={() => setPage("settings")}>
            <Icon name="refresh" size={14} /> Check for updates
          </button>
          <button class="btn" onClick={() => openUrl(REPO)}>
            <Icon name="external" size={14} /> Repository
          </button>
        </div>
      </div>

      <div class="box">
        <div class="stats four">
          <For each={info()?.gpus ?? []} fallback={<div><div class="stat-label">GPU</div><div class="stat-value">None detected</div></div>}>
            {(g) => (
              <div>
                <div class="stat-label">GPU</div>
                <div class="stat-value ellipsis" title={`${g.name} · driver ${g.driver}`}>
                  {g.name.replace(/^NVIDIA (GeForce )?/, "")}
                </div>
                <div class="small muted mono">
                  {Math.round((g.total_mib - g.used_mib) / 102.4) / 10} of {Math.round(g.total_mib / 102.4) / 10} GB free
                </div>
              </div>
            )}
          </For>
          <div>
            <div class="stat-label">CUDA (driver)</div>
            <div class="stat-value">{info()?.driver_cuda ?? "None"}</div>
          </div>
          <div>
            <div class="stat-label">CPU threads</div>
            <div class="stat-value">{info()?.cpu_threads ?? "-"}</div>
          </div>
          <div>
            <div class="stat-label">llama.cpp</div>
            <div class="stat-value">{engine()?.active ?? "Not installed"}</div>
          </div>
        </div>
      </div>

      <Group
        title="System health & drivers"
        aside={
          <button class="btn sm" disabled={checkingDrivers()} onClick={() => void checkDriversOnline()}>
            <Show when={checkingDrivers()} fallback={<Icon name="verify" size={13} />}>
              <span class="spinner" />
            </Show>
            Check GPU driver & CUDA
          </button>
        }
      >
        <For each={doctor()?.items ?? []}>
          {(item) => (
            <Setting
              compact
              title={
                <span class="row" style={{ gap: "8px" }}>
                  <span class={["health-dot", item.status]} />
                  {item.name}
                </span>
              }
              desc={item.detail}
            />
          )}
        </For>
        <For each={doctor()?.drivers ?? []}>
          {(d) => (
            <Setting
              compact
              title={
                <span class="row" style={{ gap: "8px" }}>
                  <span class={["health-dot", d.status === "update_available" ? "warn" : d.status === "error" ? "error" : d.status === "offline" ? "info" : "ok"]} />
                  GPU driver · {d.gpu_name.replace(/^NVIDIA (GeForce )?/, "")}
                </span>
              }
              desc={d.summary}
            >
              <Show when={d.status === "update_available" && d.details_url}>
                <button class="btn sm" onClick={() => openUrl(d.details_url!)}>
                  <Icon name="external" size={13} /> NVIDIA drivers
                </button>
              </Show>
            </Setting>
          )}
        </For>
        <Show when={doctor()?.cuda}>
          {(c) => (
            <Setting
              compact
              title={
                <span class="row" style={{ gap: "8px" }}>
                  <span class={["health-dot", c().status === "update_available" ? "warn" : c().status === "error" ? "error" : c().status === "up_to_date" ? "ok" : "info"]} />
                  CUDA toolkit
                </span>
              }
              desc={c().summary}
            >
              <Show when={c().status === "update_available"}>
                <button class="btn sm" onClick={() => openUrl(c().download_url)}>
                  <Icon name="external" size={13} /> CUDA downloads
                </button>
              </Show>
            </Setting>
          )}
        </Show>
        <Show when={doctorError()}>
          {(err) => (
            <div class="setting compact">
              <span class="small warn-text">Could not run online check: {err()}</span>
            </div>
          )}
        </Show>
      </Group>

      <Group title="Command line" aside={<Show when={info()?.exe_dir}><span class="small muted">CLI location: <span class="path">{info()?.exe_dir}</span></span></Show>}>
        <pre class="kbd-block">
          {`sift convert file.pdf -o out       the same converter, without the window
sift convert folder -o out -r      a folder, its subfolders mirrored
sift update check | install        check for and apply Sift updates (with rollback)
sift doctor --online               check install health, GPU driver, and CUDA toolkit
sift engine check | update         manage official llama.cpp builds
sift models status                 check the pinned models
sift config show                   show the settings shared with this window`}
        </pre>
      </Group>

      <Group title="Credits and licenses" aside={<span class="small muted">Licensed under Apache-2.0</span>}>
        <For each={CREDITS}>
          {([what, who, terms]) => (
            <Setting compact title={what} desc={`${who} · ${terms}`} />
          )}
        </For>
      </Group>
      <Show when={info()?.settings}>
        <p class="small muted">
          Settings: <span class="path">{info()?.settings}</span>
          <Show when={info()?.release_key_id}>
            {" · "}Release signing key: <span class="mono">{info()?.release_key_id}</span> (Minisign Ed25519)
          </Show>
        </p>
      </Show>
    </div>
  );
}
