import { useEffect, useState, type CSSProperties } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getLang, setLang, useT, type Lang } from "../i18n";
import { PrimaryButton, SecondaryButton } from "./Buttons";
import { ToggleSwitch } from "./ToggleSwitch";

type Profile = { name: string; ids: number[]; to: number; on: boolean };
type Config = { consented: boolean; enabled: boolean; profiles: Profile[] };
const load = () => invoke<Config>("get_replacer");
const save = (config: Config) => invoke("set_replacer", { config });

const TEXT = {
  en: {
    terms: "Replacer consent",
    body: "Replacer runs a proxy on this PC, adds a certificate to Roblox and rewrites asset requests. Roblox may treat this as breaking its Terms of Use and suspend your account. Agreeing does not remove that risk.",
    agree: "I understand and agree", decline: "Don't use Replacer",
    hint: "Swap one asset for another by ID. Applies the next time you launch Roblox from Luna. Keep Luna open while playing.",
    enable: "Enable Replacer", name: "Profile name", namePh: "Optional", ids: "Asset IDs",
    idsPh: "Separated by commas or spaces", to: "Replace with", toPh: "Asset ID",
    add: "Add new", update: "Save changes", cancel: "Cancel", edit: "Edit", remove: "Delete",
    none: "No profiles yet.", bad: "Enter asset IDs as numbers.",
  },
  ko: {
    terms: "Replacer 이용 동의",
    body: "Replacer는 이 PC에서 프록시를 실행하고 Roblox에 인증서를 추가해 에셋 요청을 바꿉니다. Roblox가 이를 이용 약관 위반으로 판단해 계정을 정지할 수 있습니다. 동의해도 이 위험은 없어지지 않습니다.",
    agree: "이해했으며 동의합니다", decline: "Replacer 사용 안 함",
    hint: "ID로 에셋을 다른 에셋으로 바꿉니다. 다음에 Luna에서 Roblox를 실행할 때 적용됩니다. 플레이 중에는 Luna를 종료하지 마세요.",
    enable: "Replacer 사용", name: "프로필 이름", namePh: "선택 사항", ids: "에셋 ID",
    idsPh: "쉼표나 공백으로 구분", to: "바꿀 에셋", toPh: "에셋 ID",
    add: "새로 추가", update: "변경 저장", cancel: "취소", edit: "편집", remove: "삭제",
    none: "아직 프로필이 없습니다.", bad: "에셋 ID는 숫자로 입력하세요.",
  },
};

/** First run: language, then consent. */
export function Onboarding() {
  useT();
  const [step, setStep] = useState(() => (localStorage.getItem("onboarded") ? 2 : 0));
  if (step === 2) return null;
  const x = TEXT[getLang()];
  const finish = async (consented: boolean) => {
    if (consented) await save({ ...(await load()), consented });
    localStorage.setItem("onboarded", "1");
    setStep(2);
  };
  const choose = (lang: Lang) => { setLang(lang); setStep(1); };
  return (
    <div style={{ position: "fixed", inset: 0, zIndex: 1000, display: "grid", placeItems: "center", background: "#000d", color: "#fff" }}>
      <div style={{ width: 420, maxWidth: "90%", padding: 24, borderRadius: 16, background: "#1b1d2a", display: "grid", gap: 12 }}>
        {step === 0 ? (
          <>
            <h3>Language / 언어</h3>
            <PrimaryButton onClick={() => choose("en")}>English</PrimaryButton>
            <PrimaryButton onClick={() => choose("ko")}>한국어</PrimaryButton>
          </>
        ) : (
          <>
            <h3>{x.terms}</h3>
            <p>{x.body}</p>
            <PrimaryButton onClick={() => finish(true)}>{x.agree}</PrimaryButton>
            <SecondaryButton onClick={() => finish(false)}>{x.decline}</SecondaryButton>
          </>
        )}
      </div>
    </div>
  );
}

const box: CSSProperties = { border: "1px solid rgba(128,128,160,.3)", borderRadius: 12, padding: 12, display: "grid", gap: 8 };
const input: CSSProperties = { font: "inherit", color: "inherit", background: "rgba(128,128,160,.12)", border: "1px solid rgba(128,128,160,.3)", borderRadius: 8, padding: "8px 10px", width: "100%" };
const row: CSSProperties = { display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" };
const empty = { name: "", ids: "", to: "" };

export function ReplacerSection() {
  useT();
  const x = TEXT[getLang()];
  const [config, setConfig] = useState<Config | null>(null);
  const [form, setForm] = useState(empty);
  const [editing, setEditing] = useState<number | null>(null);
  const [message, setMessage] = useState("");
  useEffect(() => { load().then(setConfig).catch((e) => setMessage(String(e))); }, []);
  if (!config) return <p>{message}</p>;

  const apply = async (next: Config) => {
    try { await save(next); setConfig(next); setMessage(""); } catch (e) { setMessage(String(e)); }
  };
  const reset = () => { setForm(empty); setEditing(null); };
  const submit = async () => {
    const parts = form.ids.split(/[\s,;]+/).filter(Boolean);
    if (!parts.length || ![...parts, form.to.trim()].every((v) => /^\d+$/.test(v))) return setMessage(x.bad);
    const profile = { name: form.name.trim(), ids: parts.map(Number), to: Number(form.to), on: editing === null || config.profiles[editing].on };
    const profiles = editing === null ? [...config.profiles, profile] : config.profiles.map((p, i) => (i === editing ? profile : p));
    await apply({ ...config, profiles });
    reset();
  };
  const field = (key: keyof typeof empty, label: string, placeholder: string) => (
    <label style={{ display: "grid", gridTemplateColumns: "110px 1fr", alignItems: "center", gap: 8 }}>
      {label}
      <input style={input} placeholder={placeholder} value={form[key]} onChange={(e) => setForm({ ...form, [key]: e.target.value })} />
    </label>
  );

  return (
    <section className="appearance-block">
      <h3>Replacer</h3>
      <p className="appearance-hint">{x.hint}</p>
      {!config.consented ? (
        <div style={box}>
          <p>{x.body}</p>
          <PrimaryButton onClick={() => apply({ ...config, consented: true })}>{x.agree}</PrimaryButton>
        </div>
      ) : (
        <div style={{ display: "grid", gap: 10 }}>
          <div style={row}>
            <ToggleSwitch label={x.enable} checked={config.enabled} onChange={(enabled) => apply({ ...config, enabled })} />
            <span>{x.enable}</span>
          </div>
          {!config.profiles.length && <p className="appearance-hint">{x.none}</p>}
          {config.profiles.map((p, i) => (
            <div key={i} style={{ ...box, ...row }}>
              <ToggleSwitch label={p.name || String(p.to)} checked={p.on}
                onChange={(on) => apply({ ...config, profiles: config.profiles.map((q, j) => (j === i ? { ...q, on } : q)) })} />
              <span style={{ flex: 1 }}>{p.name && <b>{p.name} </b>}{p.ids.join(", ")} → {p.to}</span>
              <SecondaryButton onClick={() => { setEditing(i); setForm({ name: p.name, ids: p.ids.join(", "), to: String(p.to) }); }}>{x.edit}</SecondaryButton>
              <SecondaryButton onClick={() => { reset(); apply({ ...config, profiles: config.profiles.filter((_, j) => j !== i) }); }}>{x.remove}</SecondaryButton>
            </div>
          ))}
          <div style={box}>
            {field("name", x.name, x.namePh)}
            {field("ids", x.ids, x.idsPh)}
            {field("to", x.to, x.toPh)}
            <div style={row}>
              <PrimaryButton onClick={submit}>{editing === null ? x.add : x.update}</PrimaryButton>
              {editing !== null && <SecondaryButton onClick={reset}>{x.cancel}</SecondaryButton>}
            </div>
          </div>
        </div>
      )}
      <p>{message}</p>
    </section>
  );
}
