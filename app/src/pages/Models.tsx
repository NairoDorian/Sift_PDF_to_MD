import type { JSX } from "@solidjs/web";
import { For, Show } from "solid-js";
import { Icon } from "../components/Icon";
import { ConfirmButton, FolderSetting, Group, PageHead, Progress, Seg, Setting } from "../components/ui";
import { gb } from "../lib/format";
import {
  anyModelDownloading,
  checkRevisions,
  checkingRevisions,
  converting,
  deleteModel,
  downloadModel,
  downloadingModels,
  engineBusy,
  gemmaModel,
  gemmaModelId,
  isGemmaModel,
  modelNote,
  modelProgress,
  models,
  overview,
  requiredModels,
  revisions,
  saveSetting,
  verifyModel,
  verifyingModel,
  type GemmaModel,
} from "../lib/store";

/* The pinned models (catalog/*.toml): Surya 2.5, Surya layout (rf-detr), and Gemma 4 (E4B or E2B,
   both always QAT Q4_K_XL — never Q2). Each is downloaded from its official Hugging Face repository
   at a tested revision and verified by SHA-256. */

export default function Models(): JSX.Element {
  const installedTotal = () => models().filter((m) => m.installed).reduce((a, m) => a + m.size, 0);
  const requiredMissing = () => requiredModels().filter((m) => !m.installed);
  const downloading = () => anyModelDownloading();
  const blocked = () => converting() || engineBusy();
  const gemmaForId = (id: string): GemmaModel => (id === "gemma-4-e2b-qat" ? "e2b" : "e4b");
  return (
    <div class="page">
      <PageHead
        title="Models"
        desc="Each model is downloaded from its official Hugging Face repository at a pinned, tested revision and verified by SHA-256. Using a model implies accepting its license."
      />

      <Group title="Storage" aside={<span class="small muted mono">{gb(installedTotal())} installed</span>}>
        <FolderSetting kind="models" title="Models folder" />
      </Group>

      <Group title="Gemma model">
        <Setting
          title="Active Gemma model (Q4)"
          desc={
            gemmaModel() === "e2b"
              ? "Gemma 4 E2B (UD-Q4_K_XL, ~3.7 GB) — default, lighter and faster with lower VRAM usage while keeping Q4 quantization."
              : "Gemma 4 E4B (UD-Q4_K_XL, ~5.3 GB) — optional higher-accuracy variant for figure descriptions and the LLM pass."
          }
          info="Both variants use Unsloth's QAT UD-Q4_K_XL quantization (never Q2) with the MTP speculative drafter. E2B is lighter, faster, and fits easily on 6–8 GB GPUs; E4B gives maximum detail and reasoning on dense schematics and complex tables."
          infoDefault="E2B (Q4)"
        >
          <Seg<GemmaModel>
            label="Active Gemma model"
            disabled={converting()}
            value={gemmaModel()}
            options={[
              { value: "e2b", label: "E2B (Q4)", title: "Gemma 4 E2B QAT UD-Q4_K_XL (~3.7 GB, default)" },
              { value: "e4b", label: "E4B (Q4)", title: "Gemma 4 E4B QAT UD-Q4_K_XL (~5.3 GB, higher accuracy)" },
            ]}
            onChange={(v) => void saveSetting("gemma", "model", v)}
          />
        </Setting>
      </Group>

      <section class="group">
        <div class="group-head">
          <h2>Models</h2>
          <div class="aside">
            <button class="btn sm" disabled={checkingRevisions()} onClick={() => void checkRevisions()}>
              <Show when={checkingRevisions()} fallback={<Icon name="refresh" size={13} />}>
                <span class="spinner" />
              </Show>
              Check for new revisions
            </button>
            <Show when={requiredMissing().length}>
              <button class="btn sm primary" disabled={!overview()?.models_dir || downloading() || blocked()} onClick={() => void downloadModel("all")}>
                <Icon name="download" size={13} /> Download required ({gb(requiredMissing().reduce((a, m) => a + m.size, 0))})
              </button>
            </Show>
          </div>
        </div>
        <div class="cards">
          <For each={models()} keyed={(m) => m.id}>
            {(m) => {
              const p = () => modelProgress()[m().id];
              const isDownloading = () => !!p() || !!downloadingModels()[m().id];
              const isVerifying = () => !!verifyingModel()[m().id];
              const n = () => modelNote()[m().id];
              const isGemma = () => isGemmaModel(m().id);
              const isActiveGemma = () => m().id === gemmaModelId();
              const isOptionalGemma = () => isGemma() && !isActiveGemma();
              return (
                <div class={["box model-card", { "active-card": isActiveGemma() }]}>
                  <div class="top">
                    <div class="what">
                      <div class="name">{m().name}</div>
                      <div class="small muted">{m().role}</div>
                    </div>
                    <div class="row" style={{ gap: "6px" }}>
                      <Show when={isActiveGemma()}>
                        <span class="badge accent">Active</span>
                      </Show>
                      <Show
                        when={isDownloading()}
                        fallback={
                          <span class={["badge", m().installed ? "ok" : isOptionalGemma() ? "" : "warn"]}>
                            {m().installed ? "Installed" : isOptionalGemma() ? "Optional" : "Missing"}
                          </span>
                        }
                      >
                        <span class="badge accent">Downloading</span>
                      </Show>
                    </div>
                  </div>
                  <div class="facts">
                    <span>
                      Size <b>{gb(m().size)}</b>
                    </span>
                    <span>
                      Revision <b>{m().revision.slice(0, 8)}</b>
                    </span>
                    <span>{m().license}</span>
                  </div>
                  <Show when={p()}>
                    {(x) => (
                      <div class="stack" style={{ gap: "4px" }}>
                        <Progress value={x().done} max={x().total} />
                        <span class="small muted mono">
                          {x().phase} {x().file.split("/").pop()} · {gb(x().done)} / {gb(x().total)}
                        </span>
                      </div>
                    )}
                  </Show>
                  <div class="row">
                    <Show
                      when={m().installed}
                      fallback={
                        <button
                          class={["btn sm", { primary: !isOptionalGemma() }]}
                          disabled={!overview()?.models_dir || isDownloading() || blocked()}
                          onClick={() => void downloadModel(m().id)}
                        >
                          <Icon name="download" size={13} /> Download
                        </button>
                      }
                    >
                      <Show when={isOptionalGemma()}>
                        <button class="btn sm primary" disabled={converting()} onClick={() => void saveSetting("gemma", "model", gemmaForId(m().id))}>
                          Use
                        </button>
                      </Show>
                      <button class="btn sm" disabled={isVerifying() || isDownloading()} onClick={() => void verifyModel(m().id)}>
                        <Icon name="verify" size={13} /> {isVerifying() ? "Verifying..." : "Verify"}
                      </button>
                      <ConfirmButton
                        label="Delete"
                        confirm={`Delete ${gb(m().size)}?`}
                        disabled={blocked() || isDownloading() || isVerifying()}
                        onConfirm={() => void deleteModel(m().id)}
                      />
                    </Show>
                  </div>
                  <Show when={n() || revisions()[m().id] || (!m().installed && !isOptionalGemma() && m().missing.length)}>
                    <div class="small">
                      <Show when={n()}>{(x) => <div class={x().level === "error" ? "error-text" : x().level === "ok" ? "ok-text" : "muted"}>{x().text}</div>}</Show>
                      <Show when={revisions()[m().id]}>
                        <div class="muted">{revisions()[m().id]}</div>
                      </Show>
                      <Show when={!m().installed && !isOptionalGemma() && !n() && m().missing.length}>
                        <div class="muted">Missing: {m().missing.join(", ")}</div>
                      </Show>
                    </div>
                  </Show>
                </div>
              );
            }}
          </For>
        </div>
      </section>
    </div>
  );
}
