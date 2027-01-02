//! The most-played games right now (Roblox's public Charts feed), and joining one of them.

use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

#[derive(Serialize)]
pub struct Game {
    place_id: u64,
    name: String,
    playing: u64,
    icon: Option<String>,
}

async fn json(client: &reqwest::Client, url: &str) -> Result<Value, String> {
    let response = client.get(url).send().await.and_then(|r| r.error_for_status());
    response.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn popular_games() -> Result<Vec<Game>, String> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(8)).build().map_err(|e| e.to_string())?;
    // sessionId has to be there; its value does not matter
    let chart = json(&client, "https://apis.roblox.com/explore-api/v1/get-sort-content?sessionId=luna&sortId=top-playing-now&device=computer&country=all").await?;
    let top: Vec<&Value> = chart["games"]
        .as_array()
        .ok_or("Roblox sent no games")?
        .iter()
        .filter(|g| !g["isSponsored"].as_bool().unwrap_or(false))
        .take(30) // five screens of six
        .collect();
    let ids: Vec<String> = top.iter().filter_map(|g| g["universeId"].as_u64()).map(|i| i.to_string()).collect();
    let url = format!("https://thumbnails.roblox.com/v1/games/icons?universeIds={}&size=150x150&format=Png", ids.join(","));
    let icons = json(&client, &url).await.unwrap_or_default();
    Ok(top
        .into_iter()
        .filter_map(|g| {
            let universe = g["universeId"].as_u64();
            Some(Game {
                place_id: g["rootPlaceId"].as_u64()?,
                name: g["name"].as_str()?.to_string(),
                playing: g["playerCount"].as_u64().unwrap_or(0),
                icon: icons["data"]
                    .as_array()
                    .and_then(|list| list.iter().find(|i| i["targetId"].as_u64() == universe))
                    .and_then(|i| i["imageUrl"].as_str())
                    .map(str::to_string),
            })
        })
        .collect())
}

#[tauri::command]
pub async fn play_place(app_handle: tauri::AppHandle, place_id: u64) -> Result<(), String> {
    let link = crate::accounts::play_link(place_id)?;
    crate::launch::launch_roblox(&app_handle, vec![link]).await.map(|_| ())
}
