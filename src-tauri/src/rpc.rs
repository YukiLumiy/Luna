//! Discord Rich Presence watcher thread. Talks only to the local Discord client
//! and Roblox's public web API; it does not touch Roblox's process or files.

use crate::settings::get_settings;
use discord_rich_presence::activity::{Activity, Assets, Button, Party, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use serde_json::Value;
use std::time::Duration;
use sysinfo::System;

/// Application ID from https://discord.com/developers/applications
/// (the application's name is what Discord shows after "Playing").
const DISCORD_APP_ID: &str = "1587350881702117459";

/// Creator name and icon of one game, kept until the player changes games.
/// Third line of the card; Discord adds "(3 of 8)" after it when the server size is known.
const FOOTER: &str = "In a server";
/// Name of the Art Asset (Developer Portal) shown as the corner badge.
const BADGE_ASSET: &str = "luna";

#[derive(Default)]
struct GameCard {
    place_id: u64,
    creator: Option<String>,
    icon: Option<String>,
}

async fn json(client: &reqwest::Client, url: String) -> Option<Value> {
    client.get(url).send().await.ok()?.error_for_status().ok()?.json().await.ok()
}

async fn game_card(place_id: u64) -> Option<GameCard> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(8)).build().ok()?;
    let universe = json(&client, format!("https://apis.roblox.com/universes/v1/places/{place_id}/universe")).await?;
    let id = universe["universeId"].as_u64()?;
    let games = json(&client, format!("https://games.roblox.com/v1/games?universeIds={id}")).await?;
    let icons = json(&client, format!("https://thumbnails.roblox.com/v1/games/icons?universeIds={id}&size=512x512&format=Png")).await;
    Some(GameCard {
        place_id,
        creator: games["data"][0]["creator"]["name"].as_str().map(str::to_string),
        icon: icons.and_then(|v| v["data"][0]["imageUrl"].as_str().filter(|u| !u.is_empty()).map(str::to_string)),
    })
}

pub(crate) fn run_discord_rpc_watcher() {
    if DISCORD_APP_ID.is_empty() {
        return;
    }
    let mut client: Option<DiscordIpcClient> = None;
    let mut session_start: Option<i64> = None;
    let mut card = GameCard::default();
    let mut sys = System::new();

    loop {
        std::thread::sleep(Duration::from_secs(5));
        sys.refresh_all();

        let enabled = get_settings().map(|s| s.discord_rpc_enabled).unwrap_or(false);
        let running = sys
            .processes_by_name(std::ffi::OsStr::new("RobloxPlayerBeta.exe"))
            .next()
            .is_some();

        if !enabled || !running {
            if let Some(mut c) = client.take() {
                let _ = c.clear_activity();
                let _ = c.close();
            }
            session_start = None;
            continue;
        }

        if client.is_none() {
            let Ok(mut c) = DiscordIpcClient::new(DISCORD_APP_ID) else { continue };
            if c.connect().is_err() {
                continue;
            }
            client = Some(c);
        }
        let Some(c) = client.as_mut() else { continue };
        let start = *session_start.get_or_insert_with(chrono_now);

        let game = crate::activity::current_game();
        if let Some(place_id) = game.as_ref().and_then(|g| g.place_id) {
            if card.place_id != place_id {
                // a failed lookup leaves the card empty and is tried again next round
                card = tauri::async_runtime::block_on(game_card(place_id)).unwrap_or_default();
            }
        }

        let footer = crate::accounts::discord_name().map_or_else(|| FOOTER.to_string(), |n| format!("Playing as {n}"));

        let sent = match &game {
            Some(g) => {
                let card = Some(&card).filter(|k| Some(k.place_id) == g.place_id);
                let by = card.and_then(|k| k.creator.as_ref()).map(|n| format!("by {n}"));
                let url = g.place_id.map(|id| format!("https://www.roblox.com/games/{id}"));
                let title = format!("{} with Luna", g.game);
                let mut a = Activity::new()
                    .details(by.as_deref().unwrap_or("Roblox"))
                    .state(footer.as_str())
                    .timestamps(Timestamps::new().start(g.joined_at as i64));
                if let Some(icon) = card.and_then(|k| k.icon.as_deref()) {
                    a = a.assets(
                        Assets::new().large_image(icon).large_text(&g.game).small_image(BADGE_ASSET).small_text("Luna"),
                    );
                }
                if let (Some(now), Some(max)) = (g.players, g.max_players) {
                    if now > 0 && max >= now {
                        a = a.party(Party::new().id("luna").size([now as i32, max as i32]));
                    }
                }
                if let Some(url) = url.as_deref() {
                    a = a.buttons(vec![Button::new("View game", url)]);
                }
                send_named(c, &a, &title)
            }
            None => c.set_activity(
                Activity::new()
                    .details("In the Roblox app")
                    .state("Launched via Luna")
                    .timestamps(Timestamps::new().start(start)),
            ),
        };
        // Discord was closed or restarted: connect again next round
        if sent.is_err() {
            client = None;
        }
    }
}

/// Like `set_activity`, but also replaces the bold title (the crate has no field for it).
fn send_named(c: &mut DiscordIpcClient, activity: &Activity, title: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut activity = serde_json::to_value(activity)?;
    // Discord allows at most 128 characters
    activity["name"] = title.chars().take(128).collect::<String>().into();
    c.send(
        serde_json::json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": activity },
            "nonce": format!("luna-{}", chrono_now()),
        }),
        1,
    )
}

pub(crate) fn chrono_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
