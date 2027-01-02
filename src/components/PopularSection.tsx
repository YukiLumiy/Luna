import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useT } from "../i18n";

interface Game { place_id: number; name: string; playing: number; icon: string | null }

const SEEN = "luna.topGames";

/** The six on the first screen, in any order: what the notice compares. */
const topSix = (games: Game[]) => JSON.stringify(games.slice(0, 6).map((g) => g.place_id).sort());

function remember(games: Game[]) {
  try {
    localStorage.setItem(SEEN, topSix(games));
  } catch {
    /* no notice next time */
  }
}

/** Shown once after start-up when the six games are not the ones last seen. */
export function PopularToast({ onOpen }: { onOpen: () => void }) {
  const t = useT();
  const [fresh, setFresh] = useState<Game[] | null>(null);

  useEffect(() => {
    let before: string | null = null;
    try {
      before = localStorage.getItem(SEEN);
    } catch {
      return;
    }
    if (!before || checked) return;
    checked = true;
    void invoke<Game[]>("popular_games")
      .then((games) => {
        if (games.length && topSix(games) !== before) setFresh(games);
      })
      .catch(() => undefined);
  }, []);

  if (!fresh) return null;
  const done = (open: boolean) => {
    remember(fresh);
    setFresh(null);
    if (open) onOpen();
  };
  return (
    <div className="update-toast" role="status">
      <div className="update-toast-dot" aria-hidden />
      <div className="update-toast-text">
        <strong>{t("games.changed")}</strong>
      </div>
      <div className="update-toast-actions">
        <button className="update-toast-btn update-toast-btn--main" onClick={() => done(true)}>{t("games.view")}</button>
        <button className="update-toast-btn" onClick={() => done(false)}>{t("update.later")}</button>
      </div>
    </div>
  );
}

let checked = false;

export function PopularSection() {
  const t = useT();
  const [games, setGames] = useState<Game[]>([]);
  const [page, setPage] = useState(0);
  const [back, setBack] = useState(false);
  const pages = Math.ceil(games.length / 6);
  const turn = (step: number) => {
    setBack(step < 0);
    setPage((p) => (p + step + pages) % pages);
  };
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const load = () =>
    run(async () => {
      const list = await invoke<Game[]>("popular_games");
      setGames(list);
      setPage(0);
      remember(list);
    });

  useEffect(() => {
    void load();
  }, []);

  async function run(task: () => Promise<void>) {
    setBusy(true);
    setError("");
    try {
      await task();
    } catch (e) {
      if (String(e) !== "KEPT") setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="appearance-block" id="popular-games">
      <h3>{t("games.heading")}</h3>
      <div key={page} className={`games-grid ${back ? "games-grid--back" : ""}`}>
        {games.slice(page * 6, page * 6 + 6).map((g) => (
          <button key={g.place_id} className="game-tile" disabled={busy} title={g.name} onClick={() => void run(() => invoke("play_place", { placeId: g.place_id }))}>
            {g.icon && <img src={g.icon} alt="" />}
            <strong>{g.name}</strong>
            <span>{g.playing.toLocaleString()} {t("games.playing")}</span>
          </button>
        ))}
      </div>
      {games.length > 6 ? (
        <div className="games-pager">
          <button className="reset-btn" onClick={() => turn(-1)}>‹ {t("games.prev")}</button>
          <span aria-live="polite">{page + 1} / {pages}</span>
          <button className="reset-btn" onClick={() => turn(1)}>{t("games.next")} ›</button>
        </div>
      ) : busy ? (
        <p className="appearance-hint">{t("common.working")}</p>
      ) : (
        games.length === 0 && (
          <button className="apply-btn apply-btn--full" onClick={() => void load()}>{t("games.retry")}</button>
        )
      )}
      {error && <p className="flag-error">{error}</p>}
    </section>
  );
}
