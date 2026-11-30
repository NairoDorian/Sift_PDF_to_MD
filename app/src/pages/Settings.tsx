import type { JSX } from "@solidjs/web";
import { createSignal, Show } from "solid-js";
import { Icon } from "../components/Icon";
import { Callout, ConfirmButton, Group, PageHead, Progress, Seg, Setting, Toggle } from "../components/ui";
import { dirName, mb } from "../lib/format";
import {
  anyModelDownloading,
  appUpdateCheck,
  appUpdateChecking,
  appUpdateDownloading,
  appUpdateError,
  appUpdateInstalling,
  appUpdateProgress,
  appUpdateStaged,
  appUpdateStatus,
  checkAppUpdate,
  converting,
  engineBusy,
  installAppUpdate,
  motion,
  oneClickAppUpdate,
  openPath,
  openUrl,
  overview,
  rollbackAppUpdate,
  saveSetting,
  setMotion,
  setPage,
  setTheme,
  settings,
  systemReducesMotion,
  theme,
  type Motion,
  type Theme,
} from "../lib/store";

/* What has no other home. Every setting lives in one place only: conversion options on Convert,
   engine settings on Engine, models folder and Gemma variant on Models, app updates and window
   preferences here. This page links to the other pages instead of repeating them. */

type UpdateLane = "release" | "dev";

export default function SettingsPage(): JSX.Element {
  const [showNotes, setShowNotes] = createSignal(false);
  const file = () => overview()?.settings_file ?? "";
  const status = () => appUpdateStatus();
  const check = () => appUpdateCheck();
  const staged = () => appUpdateStaged();
  const busy = () => converting() || engineBusy() || anyModelDownloading();
  const lane = (): UpdateLane => {
    const ln = settings()?.updates.lane;
    if (ln === "release" || ln === "stable") return "release";
    if (ln === "dev" || ln === "beta") return "dev";
    return (status()?.lane ?? overview()?.lane) === "release" ? "release" : "dev";
  };

  const modeBadge = () => {
    switch (status()?.install_mode) {
      case "dev":
        return "Development build";
      case "portable":
        return "Portable";
      case "installed":
        return "Installed";
      default:
        return "System package";
    }
  };

  const progressLabel = () => {
    const p = appUpdateProgress();
    if (!p) return "";
    if (p.phase === "verifying") return "Verifying SHA-256 & Minisign signature...";
    if (p.phase === "extracting") return "Extracting verified archive...";
    return "Downloading update";
  };

  return (
    <div class="page">
      <PageHead title="Settings" desc="Stored in a single settings file shared with the command line (sift config show)." />

      <Group
        title="App updates"
        aside={
          <button class="btn sm" disabled={appUpdateChecking() || appUpdateDownloading() || appUpdateInstalling()} onClick={() => void checkAppUpdate()}>
            <Show when={appUpdateChecking()} fallback={<Icon name="refresh" size={13} />}>
              <span class="spinner" />
            </Show>
            Check now
          </button>
        }
      >
        <Setting
          title={
            <span class="row" style={{ gap: "8px" }}>
              <span>Sift v{status()?.version ?? overview()?.version ?? ""}</span>
              <Show when={status()?.short_commit ?? overview()?.short_commit}>
                <span class="mono small muted">{status()?.short_commit ?? overview()?.short_commit}</span>
              </Show>
              <span class="badge">{modeBadge()}</span>
            </span>
          }
          desc={
            <Show
              when={staged()}
              fallback={
                <Show
                  when={check()}
                  fallback={
                    appUpdateChecking()
                      ? "Checking GitHub releases..."
                      : status()?.reason
                        ? status()!.reason!
                        : "Updates are checked only when you click Check now (or at startup if enabled)."
                  }
                >
                  {(c) => (
                    <span>
                      <Show
                        when={c().update_available}
                        fallback={
                          <span class="ok-text">
                            Up to date ({c().lane === "release" ? "Releases" : "Dev builds"} lane · latest v{c().latest_version})
                          </span>
                        }
                      >
                        <span class="accent-text">v{c().latest_version} available</span>
                        <Show when={c().published}> · {c().published}</Show>
                        <Show when={c().download_size > 0}> · {mb(c().download_size)}</Show>
                        <Show when={c().notes}>
                          {" · "}
                          <button class="link" onClick={() => setShowNotes(!showNotes())}>
                            {showNotes() ? "Hide notes" : "Release notes"}
                          </button>
                        </Show>
                      </Show>
                    </span>
                  )}
                </Show>
              }
            >
              {(v) => (
                <span class="ok-text">
                  v{v()} verified (SHA-256 + Minisign) and ready — restart swaps in ~0.3 s with automatic 15 s crash rollback.
                </span>
              )}
            </Show>
          }
        >
          <Show
            when={staged()}
            fallback={
              <Show when={check()?.update_available}>
                <Show
                  when={check()?.can_self_update}
                  fallback={
                    <button class="btn sm" onClick={() => openUrl(check()?.release_url ?? "https://github.com/NairoDorian/Sift_PDF_to_MD/releases")}>
                      <Icon name="external" size={13} /> Open release
                    </button>
                  }
                >
                  <button
                    class="btn primary"
                    disabled={busy() || appUpdateDownloading() || appUpdateInstalling()}
                    title={busy() ? "Wait for the active conversion, engine task, or model download to finish" : undefined}
                    onClick={() => void oneClickAppUpdate()}
                  >
                    <Show when={appUpdateDownloading() || appUpdateInstalling()} fallback={<Icon name="download" size={14} />}>
                      <span class="spinner" />
                    </Show>
                    {appUpdateInstalling() ? "Restarting..." : appUpdateDownloading() ? "Downloading..." : "Update & restart"}
                  </button>
                </Show>
              </Show>
            }
          >
            {(v) => (
              <button
                class="btn primary"
                disabled={busy() || appUpdateInstalling()}
                title={busy() ? "Wait for the active conversion, engine task, or model download to finish" : undefined}
                onClick={() => void installAppUpdate()}
              >
                <Show when={appUpdateInstalling()} fallback={<Icon name="refresh" size={14} />}>
                  <span class="spinner" />
                </Show>
                {appUpdateInstalling() ? "Restarting..." : `Restart to install v${v()}`}
              </button>
            )}
          </Show>
        </Setting>

        <Show when={busy() && (staged() || check()?.update_available)}>
          <div class="setting compact">
            <span class="small warn-text">Finish the active conversion, engine task, or model download before restarting Sift.</span>
          </div>
        </Show>

        <Show when={appUpdateProgress()}>
          {(p) => (
            <div class="setting stacked" style={{ display: "flex", "flex-direction": "column", "align-items": "stretch", gap: "6px" }}>
              <div class="row small">
                <span>{progressLabel()}</span>
                <span class="spacer" />
                <Show when={p().total > 0}>
                  <span class="mono muted">
                    {mb(p().done)} / {mb(p().total)}
                  </span>
                </Show>
              </div>
              <Progress value={p().total > 0 ? p().done : 1} max={p().total > 0 ? p().total : 1} />
            </div>
          )}
        </Show>

        <Show when={showNotes() && check()?.notes}>
          <div class="setting stacked">
            <pre class="release-notes">{check()!.notes}</pre>
          </div>
        </Show>

        <Show when={appUpdateError()}>
          {(err) => (
            <div class="setting compact">
              <Callout kind="error">{err()}</Callout>
            </div>
          )}
        </Show>

        <Show when={status()?.previous_version && status()?.can_self_update}>
          <Setting
            compact
            title={
              /^\d/.test(status()!.previous_version!)
                ? `Roll back to v${status()!.previous_version}`
                : `Roll back to ${status()!.previous_version}`
            }
            desc="Restore the previous installed version kept in .previous (your settings, engine, and models stay untouched)"
            info="Restores the exact previous Sift binary kept alongside your installation and restarts automatically. Your settings.toml, llama.cpp builds, and downloaded models are never touched."
          >
            <ConfirmButton
              label="Roll back"
              confirm="Restart & roll back?"
              icon="rollback"
              tone="default"
              disabled={busy() || appUpdateInstalling() || appUpdateDownloading()}
              onConfirm={() => void rollbackAppUpdate()}
            />
          </Setting>
        </Show>

        <Setting
          title="Update lane"
          desc={
            lane() === "release"
              ? "Official numbered releases (Semantic Versioning: 1.0.0, 1.0.1, 1.1.0)"
              : "Preview and development builds ahead of stable releases (also receives stable releases)"
          }
          info="Releases tracks stable numbered builds (1.0.0, 1.0.1, 1.1.0). Dev builds adds early preview builds (e.g. 1.0.1-dev.1) so you can try UI and accuracy improvements before the next stable release."
          infoDefault="Follows installed build lane"
        >
          <Seg<UpdateLane>
            label="Update lane"
            value={lane()}
            options={[
              { value: "release", label: "Releases" },
              { value: "dev", label: "Dev builds" },
            ]}
            onChange={(v) => saveSetting("updates", "lane", v)}
          />
        </Setting>

        <Setting
          title="Check for app updates at startup"
          desc="Read GitHub Releases when Sift opens and show a dot on Settings when a newer build exists"
          info="Reads only the GitHub Releases feed when Sift launches—nothing is downloaded automatically unless you also enable background downloads below."
          infoDefault="Off"
        >
          <Toggle
            label="Check for app updates at startup"
            checked={settings()?.updates.check_at_startup ?? false}
            onChange={(v) => saveSetting("updates", "check_at_startup", v)}
          />
        </Setting>

        <Setting
          title="Download updates in background"
          desc={
            status()?.can_self_update
              ? "When a startup check finds a newer build, download and verify it quietly so Restart to install is instant"
              : "Available on per-user Windows installs (disabled on development builds and system packages)"
          }
          info="Downloads and verifies the SHA-256 checksum and Minisign Ed25519 signature in the background when a startup check finds an update. Sift never restarts on its own—you still click Restart to install."
          infoDefault="Off"
        >
          <Toggle
            label="Download updates in background"
            disabled={!status()?.can_self_update}
            checked={settings()?.updates.download_in_background ?? false}
            onChange={(v) => saveSetting("updates", "download_in_background", v)}
          />
        </Setting>

        <Setting
          title="Reopen where I left off after restart"
          desc="Remember the current page, selected PDF or folder, and run options across an update restart"
          info="Saves your active tab, chosen PDF or folder path, and per-run options (like page range) right before an update swap and restores them automatically when the new version opens."
          infoDefault="On"
        >
          <Toggle
            label="Reopen where I left off after restart"
            checked={settings()?.updates.reopen_after_restart ?? true}
            onChange={(v) => saveSetting("updates", "reopen_after_restart", v)}
          />
        </Setting>
      </Group>

      <div class="two-col">
        <Group title="Appearance">
          <Setting
            title="Theme"
            desc="Follows your operating system theme"
            info="System follows your OS light/dark preference automatically. Choose Dark or Light to lock Sift's palette independently."
            infoDefault="System"
          >
            <Seg<Theme>
              label="Theme"
              value={theme()}
              options={[
                { value: "system", label: "System" },
                { value: "dark", label: "Dark" },
                { value: "light", label: "Light" },
              ]}
              onChange={setTheme}
            />
          </Setting>
          <Setting
            title="Motion"
            desc={
              motion() === "system"
                ? systemReducesMotion()
                  ? "System reduced motion is enabled: the sieve moves gently"
                  : "The sieve shakes and pours while Sift works"
                : motion() === "on"
                  ? "Play all animations"
                  : "Disable animations"
            }
            info="System follows your OS reduced-motion setting (such as Windows Animation effects). Choose On to play the full sifting and live Markdown assembly animations regardless of OS settings, or Off to keep everything static."
            infoDefault="System"
          >
            <Seg<Motion>
              label="Motion"
              value={motion()}
              options={[
                { value: "system", label: "System" },
                { value: "on", label: "On" },
                { value: "off", label: "Off" },
              ]}
              onChange={setMotion}
            />
          </Setting>
        </Group>

        <Group title="Graphics memory">
          <Setting
            title="Model scheduling"
            desc={
              settings()?.scheduler.models === "together"
                ? "Run both models at once (recommended with >6.3 GB free VRAM)"
                : "Run Surya first, then Gemma (uses less memory; faster on 8 GB GPUs)"
            }
            info="One by one stops Surya before starting Gemma (~2.2 GB peak VRAM, faster on 8 GB GPUs because nothing spills to system RAM). Together keeps both servers loaded concurrently (~5.8 GB VRAM, ideal for 12 GB+ GPUs)."
            infoDefault="One by one (Sequential)"
            infoAlign="right"
          >
            <Seg
              label="Model scheduling"
              value={settings()?.scheduler.models === "together" ? "together" : "sequential"}
              options={[
                { value: "sequential", label: "One by one" },
                { value: "together", label: "Together" },
              ]}
              onChange={(v) => saveSetting("scheduler", "models", v)}
            />
          </Setting>
        </Group>
      </div>

      <Group title="Storage locations">
        <Setting compact title="Engine folder" desc={<span class="path">{overview()?.engine_dir || "Not selected yet"}</span>}>
          <button class="btn sm ghost" onClick={() => setPage("engine")}>
            Engine page <Icon name="expand" size={12} />
          </button>
        </Setting>
        <Setting compact title="Models folder" desc={<span class="path">{overview()?.models_dir || "Not selected yet"}</span>}>
          <button class="btn sm ghost" onClick={() => setPage("models")}>
            Models page <Icon name="expand" size={12} />
          </button>
        </Setting>
        <Setting
          compact
          title={overview()?.portable ? "Settings file (portable mode)" : "Settings file"}
          desc={<span class="path">{file()}</span>}
        >
          <button class="btn sm" disabled={!file()} onClick={() => openPath(dirName(file()))}>
            <Icon name="folder" size={13} /> Open folder
          </button>
        </Setting>
      </Group>

      <p class="small muted">
        Advanced settings (server slots, sampling parameters, and individual LLM pass toggles) use tested defaults documented in docs/settings.md and can be changed via{" "}
        <code>sift config set &lt;section.key&gt; &lt;value&gt;</code>.
      </p>
    </div>
  );
}
