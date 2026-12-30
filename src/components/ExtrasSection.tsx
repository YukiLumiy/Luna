import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { useT } from "../i18n";
import { ToggleSwitch } from "./ToggleSwitch";

/** Enough for a recorder, voice chat and a few tools; keeps the panel short. */
const MAX_APPS = 5;

interface Extras { apps: string[]; close_on_leave: boolean }

export function ExtrasSection() {
  const t = useT();
  const [extras, setExtras] = useState<Extras | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    void invoke<Extras>("get_extras").then(setExtras).catch((e) => setError(String(e)));
  }, []);

  if (!extras) return error ? <p className="flag-error">{error}</p> : null;

  function save(next: Extras) {
    setError("");
    void invoke("set_extras", { extras: next })
      .then(() => setExtras(next))
      .catch((e) => setError(String(e)));
  }

  async function add() {
    const path = await open({ multiple: false, filters: [{ name: "EXE", extensions: ["exe"] }] });
    if (typeof path === "string" && extras && !extras.apps.includes(path)) save({ ...extras, apps: [...extras.apps, path] });
  }

  return (
    <section className="appearance-block">
      <h3>{t("extras.heading")}</h3>
      <p className="appearance-hint">{t("extras.appsHint")}</p>
      <ul className="extras-list">
        {extras.apps.map((path) => (
          <li key={path} title={path}>
            <span>{path.split(/[\\/]/).pop()}</span>
            <button className="reset-btn" aria-label={t("common.delete")} onClick={() => save({ ...extras, apps: extras.apps.filter((a) => a !== path) })}>
              <svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true">
                <path d="M2 2l8 8M10 2l-8 8" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
              </svg>
            </button>
          </li>
        ))}
      </ul>
      <button className="apply-btn apply-btn--full" disabled={extras.apps.length >= MAX_APPS} onClick={() => void add()}>
        {t("extras.addApp")} ({extras.apps.length}/{MAX_APPS})
      </button>
      <div className="field-row extras-row">
        <div className="field-text">
          <span className="field-label">{t("extras.closeOnLeave")}</span>
          <p className="appearance-hint">{t("extras.closeOnLeaveHint")}</p>
        </div>
        <ToggleSwitch checked={extras.close_on_leave} label={t("extras.closeOnLeave")} onChange={(on) => save({ ...extras, close_on_leave: on })} />
      </div>
      {error && <p className="flag-error">{error}</p>}
    </section>
  );
}
