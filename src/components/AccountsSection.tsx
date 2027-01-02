import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useT } from "../i18n";
import { errText } from "../api";
import { useArmed } from "../useArmed";
import { StatusLine } from "./StatusLine";

export interface AccountInfo {
  id: string;
  name: string;
  display_name: string;
  avatar: string | null;
  selected: boolean;
}

/** The first letter of a name, for an account that has no picture. */
import { AccountDetails, loadMeta, saveMeta, type AccountMeta } from "./AccountDetails";

function Initial({ name }: { name: string }) {
  return (
    <span className="account-avatar account-avatar--blank" aria-hidden>
      {name.trim().charAt(0).toUpperCase() || "?"}
    </span>
  );
}

function Avatar({ account }: { account: AccountInfo }) {
  return account.avatar ? (
    <img className="account-avatar" src={account.avatar} alt="" draggable={false} />
  ) : (
    <Initial name={account.display_name || account.name} />
  );
}

/**
 * Accounts: sign in to Roblox accounts once, pick the one Roblox should open as. Everything is
 * kept on this PC (see accounts.rs); the screen only ever sees names and pictures.
 */
export function AccountsSection() {
  const [meta, setMeta] = useState(loadMeta);
  const t = useT();
  const [accounts, setAccounts] = useState<AccountInfo[] | null>(null);
  const [busy, setBusy] = useState<"login" | "paste" | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const [pasting, setPasting] = useState(false);
  const [cookie, setCookie] = useState("");
  const { armed, arm, disarm } = useArmed();

  const load = useCallback(async () => {
    try {
      setAccounts(await invoke<AccountInfo[]>("list_accounts"));
    } catch (err) {
      setFailed(true);
      setStatus(errText(err));
      setAccounts((prev) => prev ?? []);
    }
  }, []);

  // A nickname changed on roblox.com only shows up here after asking Roblox again, which
  // list_accounts (a fast local read, used everywhere else) never does on its own. Ask once
  // when the screen opens; after that, plain reads are enough until it's opened again.
  const refresh = useCallback(async () => {
    try {
      setAccounts(await invoke<AccountInfo[]>("refresh_accounts"));
    } catch {
      void load(); // offline, or nothing to refresh yet — still show what's saved
    }
  }, [load]);

  useEffect(() => {
    void refresh();
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, [load, refresh]);

  function report(message: string | null, isError = false) {
    setStatus(message);
    setFailed(isError);
  }

  async function select(id: string | null) {
    try {
      await invoke("select_account", { id });
      report(null);
      await load();
    } catch (err) {
      report(errText(err), true);
    }
  }

  async function remove(id: string) {
    disarm();
    try {
      await invoke("remove_account", { id });
      report(null);
      await load();
    } catch (err) {
      report(errText(err), true);
    }
  }

  async function signIn() {
    if (busy) return;
    setBusy("login");
    report(t("accounts.waiting"));
    try {
      const added = await invoke<AccountInfo>("start_account_login");
      report(t("accounts.added", { name: added.display_name || added.name }));
      await load();
    } catch (err) {
      report(errText(err), true);
    } finally {
      setBusy(null);
    }
  }

  async function addByCookie() {
    if (busy || !cookie.trim()) return;
    setBusy("paste");
    report(null);
    try {
      const added = await invoke<AccountInfo>("add_account_with_cookie", { cookie });
      setCookie("");
      setPasting(false);
      report(t("accounts.added", { name: added.display_name || added.name }));
      await load();
    } catch (err) {
      report(errText(err), true);
    } finally {
      setBusy(null);
    }
  }

  const list = [...(accounts ?? [])].sort((a, b) => Number(!!meta[b.id]?.pin) - Number(!!meta[a.id]?.pin));
  const current = list.find((a) => a.selected);
  const changeMeta = (next: AccountMeta) => {
    setMeta(next);
    saveMeta(next);
  };
  const noneSelected = !list.some((a) => a.selected);

  return (
    <section className="appearance-block accounts">
      <h3>{t("accounts.heading")}</h3>
      <p className="appearance-hint">{t("accounts.hint")}</p>

      <div className="account-list" role="radiogroup" aria-label={t("accounts.heading")}>
        <button
          role="radio"
          aria-checked={noneSelected}
          className={`account-row ${noneSelected ? "account-row--on" : ""}`}
          onClick={() => select(null)}
        >
          <span className="account-avatar account-avatar--own" aria-hidden>
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
              <path d="M12.5 9.6A5.2 5.2 0 0 1 6.4 3.5a5.2 5.2 0 1 0 6.1 6.1z" fill="currentColor" />
            </svg>
          </span>
          <span className="account-text">
            <span className="account-name">{t("accounts.own")}</span>
            <span className="account-sub">{t("accounts.ownHint")}</span>
          </span>
          <span className="account-mark" aria-hidden />
        </button>

        {list.map((a) => (
          <div key={a.id} className={`account-item ${a.selected ? "account-item--on" : ""} ${armed === a.id ? "account-item--arming" : ""}`}>
            <button
              role="radio"
              aria-checked={a.selected}
              className={`account-row ${a.selected ? "account-row--on" : ""}`}
              onClick={() => select(a.id)}
            >
              <Avatar account={a} />
              <span className="account-text">
                <span className="account-name">{a.display_name || a.name}</span>
                <span className="account-sub">@{a.name}</span>
              </span>
              <span className="account-mark" aria-hidden />
            </button>
            <button
              className={`icon-btn account-remove ${armed === a.id ? "icon-btn--danger" : ""}`}
              data-armed={armed === a.id}
              aria-label={t("accounts.remove", { name: a.display_name || a.name })}
              title={armed === a.id ? undefined : t("accounts.remove", { name: a.display_name || a.name })}
              onClick={() => (armed === a.id ? void remove(a.id) : arm(a.id))}
            >
              {armed === a.id ? (
                <span className="icon-btn-text">{t("profiles.deleteConfirm")}</span>
              ) : (
                <svg width="12" height="12" viewBox="0 0 16 16" fill="none">
                  <path d="M4 4l8 8M12 4l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
                </svg>
              )}
            </button>
          </div>
        ))}
      </div>

      {current && <AccountDetails key={current.id} id={current.id} meta={meta} onMeta={changeMeta} />}

      <div className="appearance-row accounts-actions">
        <button className="apply-btn apply-btn--full" disabled={busy !== null} onClick={signIn}>
          <span className="swap-label">{busy === "login" ? t("common.working") : t("accounts.signIn")}</span>
        </button>
      </div>

      <button className="link-btn accounts-paste-toggle" onClick={() => setPasting((v) => !v)} aria-expanded={pasting}>
        {t("accounts.pasteToggle")}
      </button>
      {pasting && (
        <div className="accounts-paste">
          <p className="appearance-hint">{t("accounts.pasteHint")}</p>
          <div className="appearance-row">
            <input
              className="flag-input"
              type="password"
              value={cookie}
              placeholder={t("accounts.pastePlaceholder")}
              autoComplete="off"
              spellCheck={false}
              aria-label={t("accounts.pastePlaceholder")}
              onChange={(e) => setCookie(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && void addByCookie()}
            />
            <button className="reset-btn" disabled={busy !== null || !cookie.trim()} onClick={addByCookie}>
              {busy === "paste" ? t("common.working") : t("accounts.add")}
            </button>
          </div>
        </div>
      )}

      <p className="appearance-hint accounts-safety">{t("accounts.safety")}</p>
      <StatusLine text={status} error={failed} reserve />
    </section>
  );
}
