import { useState } from "react";
import { useT } from "../i18n";
import { Segmented } from "./Segmented";
import { FFlagPresetsSection } from "./FFlagPresetsSection";
import { FastFlagsSection } from "./FastFlagsSection";
import { FFlagProfilesSection } from "./FFlagProfilesSection";

const TABS = [
  { key: "presets", label: "ff.tabPresets" },
  { key: "flags", label: "ff.tabFlags" },
  { key: "profiles", label: "ff.tabProfiles" },
] as const;

/**
 * Everything about FastFlags in one card: one-tap presets, the flag list itself, and saved
 * sets of flags (profiles). They all read and write the same flags, so they live together; the
 * tabs only decide which part is in front. The parts stay mounted, so a half-typed flag or
 * profile name is still there when you come back to it.
 */
export function FastFlagsPanel() {
  const t = useT();
  const [tab, setTab] = useState(0);

  return (
    <section className="appearance-block fflag-panel">
      <h3>{t("flags.heading")}</h3>
      <p className="appearance-hint">{t("flags.hint")}</p>
      <div className="fflag-tabs">
        <Segmented
          options={TABS.map((x) => ({ key: x.key, label: t(x.label) }))}
          active={tab}
          onSelect={setTab}
        />
      </div>
      <div hidden={tab !== 0}>
        <FFlagPresetsSection embedded />
      </div>
      <div hidden={tab !== 1}>
        <FastFlagsSection embedded />
      </div>
      <div hidden={tab !== 2}>
        <FFlagProfilesSection embedded />
      </div>
    </section>
  );
}
