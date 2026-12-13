import { useEffect, useRef, useState, type RefObject } from "react";
import { useT } from "../i18n";

/** The jump targets of the Settings screen: `<SettingsAnchor id=…/>` marks where each starts. */
export const SETTINGS_NAV = [
  { id: "look", label: "nav.look" },
  { id: "accounts", label: "nav.accounts" },
  { id: "updates", label: "nav.updates" },
  { id: "flags", label: "nav.flags" },
  { id: "roblox", label: "nav.roblox" },
  { id: "server", label: "nav.server" },
  { id: "luna", label: "nav.luna" },
  { id: "mods", label: "nav.mods" },
] as const;

export type SettingsAnchorId = (typeof SETTINGS_NAV)[number]["id"];

/** An invisible marker the quick navigation scrolls to. */
export function SettingsAnchor({ id }: { id: SettingsAnchorId }) {
  return <span id={`set-${id}`} className="settings-anchor" aria-hidden />;
}

interface SettingsNavProps {
  /** The scrolling Settings container. */
  rootRef: RefObject<HTMLDivElement>;
}

/**
 * Settings is a long page: this sticky row of chips jumps to a part of it, and lights up the
 * part that is on screen.
 */
export function SettingsNav({ rootRef }: SettingsNavProps) {
  const t = useT();
  const [active, setActive] = useState<SettingsAnchorId>(SETTINGS_NAV[0].id);
  const rowRef = useRef<HTMLDivElement>(null);

  // Which part is on screen: the last marker that has reached the top (below this bar).
  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    let frame = 0;
    const update = () => {
      frame = 0;
      const line = root.getBoundingClientRect().top + 72;
      let current: SettingsAnchorId = SETTINGS_NAV[0].id;
      for (const item of SETTINGS_NAV) {
        const el = root.querySelector<HTMLElement>(`#set-${item.id}`);
        if (el && el.getBoundingClientRect().top <= line) current = item.id;
      }
      // at the very bottom the last part is the one being read, even if it is short
      if (root.scrollTop + root.clientHeight >= root.scrollHeight - 4) {
        current = SETTINGS_NAV[SETTINGS_NAV.length - 1].id;
      }
      setActive(current);
    };
    const onScroll = () => {
      if (!frame) frame = requestAnimationFrame(update);
    };
    root.addEventListener("scroll", onScroll, { passive: true });
    update();
    return () => {
      root.removeEventListener("scroll", onScroll);
      if (frame) cancelAnimationFrame(frame);
    };
  }, [rootRef]);

  // Keep the lit chip in view inside the (horizontally scrolling) row.
  useEffect(() => {
    const row = rowRef.current;
    const chip = row?.querySelector<HTMLElement>(`[data-nav="${active}"]`);
    if (!row || !chip) return;
    const left = chip.offsetLeft - (row.clientWidth - chip.offsetWidth) / 2;
    row.scrollTo({ left, behavior: "smooth" });
  }, [active]);

  function jump(id: SettingsAnchorId) {
    const target = rootRef.current?.querySelector<HTMLElement>(`#set-${id}`);
    if (!target) return;
    const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    target.scrollIntoView({ behavior: calm ? "auto" : "smooth", block: "start" });
  }

  return (
    <nav className="settings-nav" aria-label={t("settings.title")}>
      <div className="settings-nav-row" ref={rowRef}>
        {SETTINGS_NAV.map((item) => (
          <button
            key={item.id}
            data-nav={item.id}
            className={`settings-chip ${active === item.id ? "settings-chip--on" : ""}`}
            aria-current={active === item.id ? "true" : undefined}
            onClick={() => jump(item.id)}
          >
            {t(item.label)}
          </button>
        ))}
      </div>
    </nav>
  );
}
