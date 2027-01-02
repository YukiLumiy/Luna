import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { ToggleSwitch } from "./ToggleSwitch";
import { useT } from "../i18n";
import { PatchNotes } from "./PatchNotes";
import { allPatchNotes } from "../patchNotes";
import { autoUpdateEnabled, checkForUpdate, installUpdate, setAutoUpdate, useUpdateState } from "../updater";

/** Shows the installed version, checks GitHub for a newer one, and installs it. */
export function UpdateSection() {
  const t = useT();
  const s = useUpdateState();
  const [version, setVersion] = useState("");
  const [auto, setAuto] = useState(autoUpdateEnabled());
  const [showNotes, setShowNotes] = useState(false);
  useEffect(() => {
    getVersion().then(setVersion).catch(() => undefined);
  }, []);

  const text =
    s.kind === "checking" ? t("update.checking")
    : s.kind === "none" ? t("update.upToDate")
    : s.kind === "available" ? t("update.available", { v: s.version })
    : s.kind === "downloading" ? (s.percent !== null ? t("update.downloadingPct", { v: s.version, p: s.percent }) : t("update.downloading", { v: s.version }))
    : s.kind === "error" ? t("update.error")
    : "";

  return (
    <section className="appearance-block">
      <h3>{t("update.heading")}</h3>
      <div className={`server-card version-card ${s.kind === "available" ? "server-card--live" : ""}`}>
        <span className="server-card-head">{t("update.selected")}</span>
        <strong className="version-card-number">Luna {version}</strong>
        <div className="server-chips">
          <span className="server-chip server-chip--good">{t("update.self")}</span>
          {text && <span className="server-chip server-chip--dim">{text}</span>}
          {s.kind === "none" && <span className="server-chip">{t("update.newest")}</span>}
        </div>
        <p className="appearance-hint version-card-note">{t("update.installed", { v: version })}</p>
        {s.kind === "available" && s.notes && <p className="appearance-hint version-card-note">{s.notes.slice(0, 240)}</p>}
        {s.kind === "error" && <p className="flag-error">{s.message}</p>}
        <div className="appearance-row">
          {s.kind === "available" ? (
            <button className="apply-btn apply-btn--full" onClick={installUpdate}>
              {t("update.install", { v: s.version })}
            </button>
          ) : (
            <button className="apply-btn apply-btn--full" disabled={s.kind === "checking" || s.kind === "downloading"} onClick={() => void checkForUpdate()}>
              {t("update.check")}
            </button>
          )}
        </div>
      </div>
      <button className="reset-btn flag-reset-all" onClick={() => setShowNotes(true)}>
        {t("update.viewNotes")}
      </button>
      <div className="field-row">
        <div className="field-text">
          <span className="field-label">{t("update.startup")}</span>
          <p className="appearance-hint">{t("update.startupHint")}</p>
        </div>
        <ToggleSwitch
          checked={auto}
          label={t("update.startupToggle")}
          onChange={(on) => {
            setAuto(on);
            setAutoUpdate(on);
          }}
        />
      </div>
      {showNotes && <PatchNotes title={t("update.notesTitle")} entries={allPatchNotes()} onClose={() => setShowNotes(false)} />}
    </section>
  );
}
