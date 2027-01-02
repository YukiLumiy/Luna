import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useT } from "../i18n";
import { ToggleSwitch } from "./ToggleSwitch";

export type AccountMeta = Record<string, { note?: string; pin?: boolean }>;
const KEY = "luna.accountMeta";

export function loadMeta(): AccountMeta {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}") as AccountMeta;
  } catch {
    return {};
  }
}

export function saveMeta(meta: AccountMeta) {
  try {
    localStorage.setItem(KEY, JSON.stringify(meta));
  } catch {
    /* kept for this session only */
  }
}

interface Stats { friends: number | null; robux: number | null }

export function AccountDetails({ id, meta, onMeta }: { id: string; meta: AccountMeta; onMeta: (m: AccountMeta) => void }) {
  const t = useT();
  const [stats, setStats] = useState<Stats | null>(null);
  const [discord, setDiscord] = useState(false);
  const mine = meta[id] ?? {};
  const update = (patch: { note?: string; pin?: boolean }) => onMeta({ ...meta, [id]: { ...mine, ...patch } });

  useEffect(() => {
    let stale = false;
    setStats(null);
    void invoke<Stats>("account_stats", { id }).then((s) => !stale && setStats(s)).catch(() => undefined);
    void invoke<boolean>("get_discord_account").then(setDiscord).catch(() => undefined);
    return () => {
      stale = true;
    };
  }, [id]);

  return (
    <div className="account-details">
      <div className="account-stats">
        <div><i aria-hidden="true">R$</i><span>Robux</span><strong>{stats?.robux?.toLocaleString() ?? "–"}</strong></div>
        <div><i aria-hidden="true"><svg viewBox="0 0 16 16" width="16" height="16" fill="currentColor"><circle cx="6" cy="5" r="3" /><path d="M1 14c0-3 2.2-4.5 5-4.5s5 1.5 5 4.5z" /><circle cx="11.5" cy="5.5" r="2" /><path d="M11.5 9c2.2 0 3.5 1.4 3.5 4h-3c0-1.6-.5-2.9-1.500-3.800z" /></svg></i><span>{t("accounts.friends")}</span><strong>{stats?.friends?.toLocaleString() ?? "–"}</strong></div>
      </div>
      <textarea className="flag-input account-note" rows={2} value={mine.note ?? ""} maxLength={200} placeholder={t("accounts.note")} aria-label={t("accounts.note")} onChange={(e) => update({ note: e.target.value })} />
      <div className="field-row">
        <span className="field-label">{t("accounts.pin")}</span>
        <ToggleSwitch checked={!!mine.pin} label={t("accounts.pin")} onChange={(pin) => update({ pin })} />
      </div>
      <div className="field-row">
        <span className="field-label">{t("accounts.discord")}</span>
        <ToggleSwitch checked={discord} label={t("accounts.discord")} onChange={(on) => void invoke("set_discord_account", { on }).then(() => setDiscord(on))} />
      </div>
    </div>
  );
}
