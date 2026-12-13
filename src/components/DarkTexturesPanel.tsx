import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useT } from "../i18n";
import { errText } from "../api";
import { StatusLine } from "./StatusLine";

// What the dark set looks like: tiles lit from the textures' own relief maps, bundled with the app.
const tileUrls = import.meta.glob("../assets/dark-textures/*.jpg", {
  eager: true,
  query: "?url",
  import: "default",
}) as Record<string, string>;
const TILES = ["brick", "cobblestone", "woodplanks", "grass", "sand"];

interface DarkTexturesState {
  applied: boolean;
}

/** What apply / restore answer (see dark_textures.rs). */
interface DarkOutcome {
  files: number;
  placed_now: boolean;
}

interface DarkTexturesPanelProps {
  onApplied: () => void;
  /** Bumped by the parent when profiles changed elsewhere, so what is shown is re-read. */
  syncKey?: number;
  /** Inside the Look panel: no card or heading of its own (the tab says what it is). */
  embedded?: boolean;
  /** Told whenever the dark set switches on or off (for the tab's dot). */
  onState?: (applied: boolean) => void;
}

/**
 * Dark textures: one button puts a dark set over Roblox's textures, another puts Roblox's own
 * back. The skybox is never part of it (it lives in the same folder, and stays as it is).
 */
export function DarkTexturesPanel({ onApplied, syncKey = 0, embedded = false, onState }: DarkTexturesPanelProps) {
  const t = useT();
  const [applied, setApplied] = useState(false);
  const [busy, setBusy] = useState<"apply" | "restore" | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    onState?.(applied);
  }, [applied, onState]);

  // Read from the files, like the font and skybox blocks: it drops back by itself if the
  // pack is removed elsewhere. Checked often and whenever the window regains focus.
  const refresh = useCallback(async () => {
    try {
      const s = await invoke<DarkTexturesState>("get_dark_textures_state");
      setApplied(s.applied);
    } catch {
      // keep what is shown
    }
  }, []);

  useEffect(() => {
    void refresh();
    const timer = window.setInterval(refresh, 2000);
    window.addEventListener("focus", refresh);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", refresh);
    };
  }, [refresh, syncKey]);

  async function run(kind: "apply" | "restore") {
    if (busy) return;
    setBusy(kind);
    setStatus(null);
    setFailed(false);
    try {
      if (kind === "apply") {
        const out = await invoke<DarkOutcome>("apply_dark_textures");
        setApplied(true);
        setStatus(t(out.placed_now ? "dark.applied" : "dark.appliedLater", { n: out.files }));
      } else {
        const out = await invoke<DarkOutcome>("restore_original_textures");
        setApplied(false);
        setStatus(t(out.placed_now ? "dark.restored" : "dark.restoredLater"));
      }
      onApplied();
    } catch (err) {
      setFailed(true);
      setStatus(errText(err));
    } finally {
      setBusy(null);
      void refresh();
    }
  }

  const card = (
    <>
      <div className={`server-card ${applied ? "server-card--live" : ""}`}>
        <span className="server-card-head">{t("dark.label")}</span>
        <strong className="version-card-number">
          {applied ? t("dark.titleOn") : t("dark.titleOff")}
        </strong>
        <span className="server-meta">PlatformContent/pc/textures</span>
        <div className="server-chips">
          <span className={`server-chip ${applied ? "server-chip--good" : "server-chip--dim"}`}>
            {applied ? t("dark.chipOn") : t("dark.chipOff")}
          </span>
          <span className="server-chip server-chip--dim">{t("dark.chipSky")}</span>
        </div>
        <div className={`dark-tiles ${applied ? "dark-tiles--on" : ""}`} aria-hidden>
          {TILES.map((name) => (
            <img key={name} src={tileUrls[`../assets/dark-textures/${name}.jpg`]} alt="" draggable={false} />
          ))}
        </div>
        <span className="dark-tiles-caption">{t("dark.reference")}</span>
        <p className="appearance-hint version-card-note">{t("dark.hint")}</p>
        <div className="appearance-row dark-textures-actions">
          <button
            className="apply-btn apply-btn--full"
            onClick={() => run("apply")}
            disabled={busy !== null}
          >
            <span className="swap-label">
              {busy === "apply" ? t("common.working") : applied ? t("dark.applyAgain") : t("dark.apply")}
            </span>
          </button>
          <button
            className="reset-btn"
            onClick={() => run("restore")}
            disabled={busy !== null}
            title={t("dark.restoreTitle")}
          >
            {busy === "restore" ? t("common.working") : t("dark.restore")}
          </button>
        </div>
      </div>
      <StatusLine text={status} error={failed} reserve />
    </>
  );

  if (embedded) {
    return (
      <div className="dark-textures" aria-busy={busy !== null}>
        {card}
      </div>
    );
  }
  return (
    <section className="appearance-block dark-textures" aria-busy={busy !== null}>
      <h3>{t("dark.heading")}</h3>
      {card}
    </section>
  );
}
