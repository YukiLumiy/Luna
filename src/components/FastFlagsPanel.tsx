import { useT } from "../i18n";
import { FFlagPresetsSection } from "./FFlagPresetsSection";
import { FastFlagsSection } from "./FastFlagsSection";
import { FFlagProfilesSection } from "./FFlagProfilesSection";

/**
 * Everything about FastFlags in one card: one-tap presets, the flag list itself, and saved
 * sets of flags (profiles).
 */
export function FastFlagsPanel() {
  const t = useT();

  return (
    <section className="appearance-block fflag-panel">
      <h3>{t("flags.heading")}</h3>
      <p className="appearance-hint">{t("flags.hint")}</p>
      <h4 className="sky-mine-title fflag-title">{t("ff.tabPresets")}</h4>
      <FFlagPresetsSection embedded />
      <h4 className="sky-mine-title fflag-title">{t("ff.tabFlags")}</h4>
      <FastFlagsSection embedded />
      <h4 className="sky-mine-title fflag-title">{t("ff.tabProfiles")}</h4>
      <FFlagProfilesSection embedded />
    </section>
  );
}
