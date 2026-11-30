import type { JSX } from "@solidjs/web";
import { For, Show } from "solid-js";
import { Icon } from "../components/Icon";
import { ConfirmButton, FolderSetting, Group, PageHead, Progress } from "../components/ui";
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
  modelNote,
  modelProgress,
  models,
  overview,
  revisions,
  verifyModel,
  verifyingModel,
} from "../lib/store";

/* The three pinned models (catalog/*.toml): each from its own Hugging Face repository at a tested
   revision, every file checked against its sha256. */

export default function Models(): JSX.Element {
  const total = () => models().reduce((a, m) => a + m.size, 0);
  const missing = () => models().filter((m) => !m.installed);
  const downloading = () => anyModelDownloading();
  const blocked = () => converting() || engineBusy();
  return (
    <div class="page">
      <PageHead
        title="Models"
        desc="Each model is downloaded from its official Hugging Face repository at a pinned, tested revision and verified by SHA-256. Using a model implies accepting its license."
      />

      <Group title="Storage" aside={<span class="small muted mono">{gb(total())} total</span>}>
        <FolderSetting kind="models" title="Models folder" />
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
            <Show when={missing().length}>
              <button class="btn sm primary" disabled={!overview()?.models_dir || downloading() || blocked()} onClick={() => void downloadModel("all")}>
                <Icon name="download" size={13} /> Download {missing().length === models().length ? "all" : "missing"} ({gb(missing().reduce((a, m) => a + m.size, 0))})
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
              return (
                <div class="box model-card">
                  <div class="top">
                    <div class="what">
                      <div class="name">{m().name}</div>
                      <div class="small muted">{m().role}</div>
                    </div>
                    <Show when={isDownloading()} fallback={<span class={["badge", m().installed ? "ok" : "warn"]}>{m().installed ? "Installed" : "Missing"}</span>}>
                      <span class="badge accent">Downloading</span>
                    </Show>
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
                        <button class="btn sm primary" disabled={!overview()?.models_dir || isDownloading() || blocked()} onClick={() => void downloadModel(m().id)}>
                          <Icon name="download" size={13} /> Download
                        </button>
                      }
                    >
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
                  <Show when={n() || revisions()[m().id] || (!m().installed && m().missing.length)}>
                    <div class="small">
                      <Show when={n()}>{(x) => <div class={x().level === "error" ? "error-text" : x().level === "ok" ? "ok-text" : "muted"}>{x().text}</div>}</Show>
                      <Show when={revisions()[m().id]}>
                        <div class="muted">{revisions()[m().id]}</div>
                      </Show>
                      <Show when={!m().installed && !n() && m().missing.length}>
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
