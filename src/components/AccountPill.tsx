import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useT } from "../i18n";
import type { AccountInfo } from "./AccountsSection";

/** Home: who Roblox will open as, when an account is chosen. Opens Settings when clicked. */
export function AccountPill({ onClick, refreshKey }: { onClick: () => void; refreshKey: string }) {
  const t = useT();
  const [account, setAccount] = useState<AccountInfo | null>(null);

  const load = useCallback(async () => {
    try {
      const list = await invoke<AccountInfo[]>("list_accounts");
      setAccount(list.find((a) => a.selected) ?? null);
    } catch {
      setAccount(null);
    }
  }, []);

  useEffect(() => {
    void load();
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, [load, refreshKey]);

  if (!account) return null;
  const name = account.display_name || account.name;
  return (
    <button className="status-pill status-pill--neutral account-pill" onClick={onClick} title={t("accounts.pillTitle", { name })}>
      {account.avatar ? (
        <img src={account.avatar} alt="" draggable={false} />
      ) : (
        <span className="account-pill-blank" aria-hidden>{name.charAt(0).toUpperCase()}</span>
      )}
      <span>{name}</span>
    </button>
  );
}
