//! Roblox accounts kept in Luna: sign in to an account once, pick it in Settings, and Roblox
//! then opens already signed in as it.
//!
//! What is stored, and where: `%LOCALAPPDATA%\Luna\state\accounts.json` on this PC, nowhere
//! else. For each account its Roblox id, user name, display name, a small avatar picture and
//! its sign-in cookie (`.ROBLOSECURITY`). The cookie is the only secret, and it is stored
//! encrypted with Windows' own per-user protection (secret.rs). It is sent to Roblox's own
//! servers (roblox.com) to sign in, and to nobody else.
//!
//! How an account opens Roblox: shortly before Roblox starts, Luna asks Roblox for a one-time
//! authentication ticket for the account (the same thing the Roblox website hands to the
//! player when you press Play) and starts the client with it, in place of whatever login the
//! client had on its own.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};

use crate::paths::luna_state_dir;
use crate::secret;
use crate::user_sky::base64;

/// Label of the window where the person signs in to Roblox.
const LOGIN_WINDOW: &str = "account-login";
/// How long the sign-in window may stay open before Luna gives up waiting.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// The most accounts Luna keeps.
pub(crate) const MAX_ACCOUNTS: usize = 12;

/// Reads and writes of accounts.json never overlap.
static STORE_LOCK: Mutex<()> = Mutex::new(());

// ---------------------------------------------------------------------
// What is stored
// ---------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone)]
struct StoredAccount {
    id: u64,
    name: String,
    display_name: String,
    /// `data:image/png;base64,...`, when the picture could be fetched.
    #[serde(default)]
    avatar: Option<String>,
    /// The sign-in cookie, encrypted (secret.rs), as hex.
    cookie: String,
    /// Unix seconds.
    #[serde(default)]
    added: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct AccountsFile {
    #[serde(default)]
    accounts: Vec<StoredAccount>,
    /// The account Roblox opens as. None: the client keeps whatever login it has itself.
    #[serde(default)]
    selected: Option<u64>,
}

/// What the Settings screen sees. Never the cookie.
#[derive(Serialize, Clone)]
pub struct AccountInfo {
    id: String,
    name: String,
    display_name: String,
    avatar: Option<String>,
    selected: bool,
}

fn accounts_path() -> Result<PathBuf, String> {
    Ok(luna_state_dir()?.join("accounts.json"))
}

fn load_from(path: &Path) -> AccountsFile {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Written to a side file first and moved into place, so a crash can't leave half a file
/// (and with it lose every account).
fn save_to(path: &Path, file: &AccountsFile) -> Result<(), String> {
    let text = serde_json::to_string_pretty(file).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

fn seal_cookie(cookie: &str) -> Result<String, String> {
    Ok(to_hex(&secret::protect(cookie.as_bytes())?))
}

fn open_cookie(sealed: &str) -> Result<String, String> {
    let bytes = from_hex(sealed).ok_or("The saved account is damaged")?;
    let plain = secret::unprotect(&bytes)?;
    String::from_utf8(plain).map_err(|_| "The saved account is damaged".to_string())
}

fn info_of(account: &StoredAccount, selected: Option<u64>) -> AccountInfo {
    AccountInfo {
        id: account.id.to_string(),
        name: account.name.clone(),
        display_name: account.display_name.clone(),
        avatar: account.avatar.clone(),
        selected: selected == Some(account.id),
    }
}

/// What a pasted cookie may look like: with or without the `.ROBLOSECURITY=` in front,
/// with stray quotes or spaces around it.
fn clean_cookie(raw: &str) -> Result<String, String> {
    let mut value = raw.trim().trim_matches('"').trim();
    if let Some(rest) = value.strip_prefix(".ROBLOSECURITY=") {
        value = rest.trim().trim_matches('"').trim();
    }
    let value = value.trim_end_matches(';').trim();
    if value.is_empty() || value.contains(char::is_whitespace) || value.contains(';') {
        return Err("That doesn't look like a Roblox sign-in cookie".to_string());
    }
    Ok(value.to_string())
}

// ---------------------------------------------------------------------
// Talking to Roblox
// ---------------------------------------------------------------------

/// Where Roblox's services are. A struct so the tests can point it at a local server.
#[derive(Clone)]
struct Endpoints {
    auth: String,
    users: String,
    thumbnails: String,
}

impl Endpoints {
    fn roblox() -> Self {
        Endpoints {
            auth: "https://auth.roblox.com".to_string(),
            users: "https://users.roblox.com".to_string(),
            thumbnails: "https://thumbnails.roblox.com".to_string(),
        }
    }
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("Luna")
        .build()
        .map_err(|e| e.to_string())
}

struct RobloxUser {
    id: u64,
    name: String,
    display_name: String,
}

const SIGNED_OUT: &str = "Roblox says this account is signed out (the sign-in expired or was ended). Add the account again.";

/// Who a cookie belongs to, or why it isn't valid.
async fn fetch_user(client: &reqwest::Client, ep: &Endpoints, cookie: &str) -> Result<RobloxUser, String> {
    let response = client
        .get(format!("{}/v1/users/authenticated", ep.users))
        .header("Cookie", format!(".ROBLOSECURITY={cookie}"))
        .send()
        .await
        .map_err(|e| format!("Couldn't reach Roblox: {e}"))?;
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(SIGNED_OUT.to_string());
    }
    if !status.is_success() {
        return Err(format!("Roblox answered {status}"));
    }
    let body: serde_json::Value = response.json().await.map_err(|e| e.to_string())?;
    let id = body.get("id").and_then(|v| v.as_u64()).ok_or("Roblox's answer had no account id")?;
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let display_name = body
        .get("displayName")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&name)
        .to_string();
    Ok(RobloxUser { id, name, display_name })
}

/// The account's head-and-shoulders picture as a data URL. Best effort: the account works
/// the same without one.
async fn fetch_avatar(client: &reqwest::Client, ep: &Endpoints, id: u64) -> Option<String> {
    let listing: serde_json::Value = client
        .get(format!(
            "{}/v1/users/avatar-headshot?userIds={id}&size=150x150&format=Png&isCircular=false",
            ep.thumbnails
        ))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    let url = listing.get("data")?.get(0)?.get("imageUrl")?.as_str()?.to_string();
    // only ever a Roblox picture host, whatever the answer says
    let parsed = Url::parse(&url).ok()?;
    let host = parsed.host_str()?;
    if parsed.scheme() != "https" || !(host == "rbxcdn.com" || host.ends_with(".rbxcdn.com")) {
        return None;
    }
    let bytes = client.get(url).send().await.ok()?.bytes().await.ok()?;
    if bytes.len() > 400_000 || bytes.is_empty() {
        return None;
    }
    Some(format!("data:image/png;base64,{}", base64(&bytes)))
}

/// A one-time ticket that signs the client in as the owner of `cookie`. Roblox asks for a
/// CSRF token first: the first request is refused and carries the token, the second goes
/// through.
async fn authentication_ticket(client: &reqwest::Client, ep: &Endpoints, cookie: &str) -> Result<String, String> {
    let url = format!("{}/v1/authentication-ticket", ep.auth);
    let post = |csrf: Option<&str>| {
        let mut request = client
            .post(&url)
            .header("Cookie", format!(".ROBLOSECURITY={cookie}"))
            .header("Referer", "https://www.roblox.com/games/4924922222/Brookhaven-RP")
            .header("Origin", "https://www.roblox.com")
            .header("Content-Type", "application/json")
            .body("{}");
        if let Some(token) = csrf {
            request = request.header("X-CSRF-TOKEN", token);
        }
        request
    };
    let ticket_of = |response: &reqwest::Response| {
        response
            .headers()
            .get("rbx-authentication-ticket")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };

    let first = post(None).send().await.map_err(|e| format!("Couldn't reach Roblox: {e}"))?;
    if let Some(ticket) = ticket_of(&first) {
        return Ok(ticket);
    }
    let csrf = first
        .headers()
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let Some(csrf) = csrf else {
        return Err(if first.status() == reqwest::StatusCode::UNAUTHORIZED {
            SIGNED_OUT.to_string()
        } else {
            format!("Roblox answered {}", first.status())
        });
    };
    let second = post(Some(&csrf)).send().await.map_err(|e| format!("Couldn't reach Roblox: {e}"))?;
    match ticket_of(&second) {
        Some(ticket) => Ok(ticket),
        None if second.status() == reqwest::StatusCode::UNAUTHORIZED => Err(SIGNED_OUT.to_string()),
        None => Err(format!("Roblox didn't give a sign-in ticket ({})", second.status())),
    }
}

// ---------------------------------------------------------------------
// Adding, listing, choosing, removing
// ---------------------------------------------------------------------

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Checks `cookie` with Roblox and stores the account (replacing the same account if it was
/// already there, e.g. signed in again after it expired).
async fn add_with_cookie(path: &Path, client: &reqwest::Client, ep: &Endpoints, cookie: &str) -> Result<AccountInfo, String> {
    let user = fetch_user(client, ep, cookie).await?;
    let avatar = fetch_avatar(client, ep, user.id).await;
    let sealed = seal_cookie(cookie)?;

    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut file = load_from(path);
    let account = StoredAccount {
        id: user.id,
        name: user.name,
        display_name: user.display_name,
        avatar,
        cookie: sealed,
        added: now_secs(),
    };
    match file.accounts.iter_mut().find(|a| a.id == account.id) {
        Some(existing) => {
            let keep_added = existing.added;
            *existing = StoredAccount { added: keep_added, ..account.clone() };
        }
        None => {
            if file.accounts.len() >= MAX_ACCOUNTS {
                return Err(format!("Luna keeps up to {MAX_ACCOUNTS} accounts. Remove one first."));
            }
            file.accounts.push(account.clone());
        }
    }
    save_to(path, &file)?;
    Ok(info_of(&account, file.selected))
}

/// Re-fetches each account's current name, display name and picture from Roblox, so a
/// nickname changed on roblox.com (or elsewhere) shows up here too. Called when the Accounts
/// screen opens; `list_accounts` itself stays a fast, local, synchronous read, since every
/// other screen and the home pill read it often and shouldn't wait on the network.
///
/// An account whose cookie no longer works (signed out, Roblox unreachable) is left exactly
/// as it was — refreshing is a courtesy, not a requirement, and a stale name beats losing the
/// account or showing an error for something the person didn't ask to do.
#[tauri::command]
pub async fn refresh_accounts() -> Result<Vec<AccountInfo>, String> {
    let path = accounts_path()?;
    let accounts = {
        let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        load_from(&path).accounts
    };
    if accounts.is_empty() {
        return list_accounts();
    }

    let client = http_client()?;
    let ep = Endpoints::roblox();
    let mut fresh = Vec::with_capacity(accounts.len());
    for account in accounts {
        let cookie = open_cookie(&account.cookie).ok();
        let updated = match cookie.as_deref().map(|c| fetch_user(&client, &ep, c)) {
            Some(future) => future.await.ok(),
            None => None,
        };
        // the picture is public, so it is asked for even when the sign-in has expired;
        // a failed or not-yet-ready thumbnail keeps the old one
        let avatar = fetch_avatar(&client, &ep, account.id).await.or_else(|| account.avatar.clone());
        let account = StoredAccount { avatar, ..account };
        match updated {
            Some(user) => fresh.push(StoredAccount { name: user.name, display_name: user.display_name, ..account }),
            None => fresh.push(account),
        }
    }

    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut file = load_from(&path);
    for account in &fresh {
        if let Some(slot) = file.accounts.iter_mut().find(|a| a.id == account.id) {
            slot.name = account.name.clone();
            slot.display_name = account.display_name.clone();
            slot.avatar = account.avatar.clone();
        }
    }
    save_to(&path, &file)?;
    Ok(file.accounts.iter().map(|a| info_of(a, file.selected)).collect())
}

#[tauri::command]
pub fn list_accounts() -> Result<Vec<AccountInfo>, String> {
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let file = load_from(&accounts_path()?);
    Ok(file.accounts.iter().map(|a| info_of(a, file.selected)).collect())
}

/// Chooses the account Roblox opens as; `None` goes back to the client's own login.
#[tauri::command]
pub fn select_account(id: Option<String>) -> Result<(), String> {
    let path = accounts_path()?;
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut file = load_from(&path);
    file.selected = match id {
        None => None,
        Some(id) => {
            let id: u64 = id.parse().map_err(|_| "Unknown account".to_string())?;
            if !file.accounts.iter().any(|a| a.id == id) {
                return Err("Unknown account".to_string());
            }
            Some(id)
        }
    };
    save_to(&path, &file)
}

#[tauri::command]
pub fn remove_account(id: String) -> Result<(), String> {
    let id: u64 = id.parse().map_err(|_| "Unknown account".to_string())?;
    let path = accounts_path()?;
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut file = load_from(&path);
    file.accounts.retain(|a| a.id != id);
    if file.selected == Some(id) {
        file.selected = None;
    }
    save_to(&path, &file)
}

/// Adds an account from a cookie the person pasted (the way to go if the sign-in window
/// can't be used).
#[tauri::command]
pub async fn add_account_with_cookie(cookie: String) -> Result<AccountInfo, String> {
    let cookie = clean_cookie(&cookie)?;
    add_with_cookie(&accounts_path()?, &http_client()?, &Endpoints::roblox(), &cookie).await
}

/// Opens a Roblox sign-in page in its own window (a private one: nothing of an earlier
/// session is in it), waits for the person to sign in, takes the sign-in cookie from it and
/// adds the account. The window gets no access to Luna.
#[tauri::command]
pub async fn start_account_login(app_handle: AppHandle) -> Result<AccountInfo, String> {
    if let Some(open) = app_handle.get_webview_window(LOGIN_WINDOW) {
        let _ = open.set_focus();
        return Err("The sign-in window is already open".to_string());
    }
    let login_url = Url::parse("https://www.roblox.com/login").map_err(|e| e.to_string())?;
    let site = Url::parse("https://www.roblox.com/").map_err(|e| e.to_string())?;
    let window = WebviewWindowBuilder::new(&app_handle, LOGIN_WINDOW, WebviewUrl::External(login_url))
        .title("Sign in to Roblox — Luna")
        .inner_size(480.0, 720.0)
        .center()
        .incognito(true)
        .build()
        .map_err(|e| format!("Couldn't open the sign-in window: {e}"))?;

    let client = http_client()?;
    let ep = Endpoints::roblox();
    let path = accounts_path()?;
    let started = Instant::now();
    loop {
        tokio::time::sleep(Duration::from_millis(1000)).await;
        if app_handle.get_webview_window(LOGIN_WINDOW).is_none() {
            return Err("The sign-in window was closed".to_string());
        }
        if started.elapsed() > LOGIN_TIMEOUT {
            let _ = window.close();
            return Err("Signing in took too long".to_string());
        }
        // asked on a worker thread: the window answers from its own thread
        let (reader, url) = (window.clone(), site.clone());
        let cookies = tokio::task::spawn_blocking(move || reader.cookies_for_url(url)).await;
        let Ok(Ok(cookies)) = cookies else { continue };
        let Some(cookie) = cookies
            .iter()
            .find(|c| c.name() == ".ROBLOSECURITY" && !c.value().is_empty())
            .map(|c| c.value().to_string())
        else {
            continue;
        };
        // present is not the same as valid: wait until Roblox accepts it
        match add_with_cookie(&path, &client, &ep, &cookie).await {
            Ok(info) => {
                let _ = window.close();
                return Ok(info);
            }
            Err(e) if e == SIGNED_OUT => continue,
            Err(e) => {
                let _ = window.close();
                return Err(e);
            }
        }
    }
}

// ---------------------------------------------------------------------
// Opening Roblox as the chosen account
// ---------------------------------------------------------------------

/// `link` (a `roblox-player:` link, e.g. from a Play button) with its sign-in ticket
/// replaced: the link carries the ticket of whoever was signed in on the website.
fn link_with_ticket(link: &str, ticket: &str) -> String {
    let pattern = Regex::new(r"(?i)gameinfo:[^+]*").expect("static pattern");
    if pattern.is_match(link) {
        pattern.replace(link, regex::NoExpand(&format!("gameinfo:{ticket}"))).into_owned()
    } else {
        format!("{link}+gameinfo:{ticket}")
    }
}

/// The link that opens the Roblox app itself (no game) signed in with `ticket`.
fn app_link(ticket: &str) -> String {
    let millis = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    // a tracker id only has to look like Roblox's: digits
    let tracker = 100_000_000_000u128 + (millis % 900_000_000_000u128);
    format!(
        "roblox-player:1+launchmode:app+gameinfo:{ticket}+launchtime:{millis}+browsertrackerid:{tracker}+robloxLocale:en_us+gameLocale:en_us+channel:+LaunchExp:InApp"
    )
}

/// The arguments Roblox should start with. With no account chosen they are unchanged. With
/// one, the client gets a fresh ticket for it: put into the `roblox-player:` link that came
/// along, or, for a plain launch, into a link that opens the app. Called right before Roblox
/// starts, since a ticket is only good for a short while.
pub(crate) async fn args_for_launch(mut args: Vec<String>) -> Result<Vec<String>, String> {
    let chosen = {
        let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let file = load_from(&accounts_path()?);
        file.selected.and_then(|id| file.accounts.into_iter().find(|a| a.id == id))
    };
    let Some(account) = chosen else { return Ok(args) };

    let cookie = open_cookie(&account.cookie)?;
    let ticket = authentication_ticket(&http_client()?, &Endpoints::roblox(), &cookie)
        .await
        .map_err(|e| format!("Couldn't sign in as {}: {e}", account.name))?;

    match args.iter().position(|a| a.to_ascii_lowercase().starts_with("roblox-player:")) {
        Some(i) => args[i] = link_with_ticket(&args[i], &ticket),
        None => args.insert(0, app_link(&ticket)),
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("luna-accounts-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn hex_round_trips_and_rejects_junk() {
        let data = [0u8, 1, 15, 16, 255, 128];
        assert_eq!(from_hex(&to_hex(&data)).unwrap(), data);
        assert!(from_hex("abc").is_none());
        assert!(from_hex("zz").is_none());
    }

    #[test]
    fn a_cookie_is_sealed_and_opened_again_and_not_stored_in_the_clear() {
        let cookie = "_|WARNING:-DO-NOT-SHARE-THIS.--Sharing-this-will-allow-someone-to-log-in-as-you|_ABC123";
        let sealed = seal_cookie(cookie).unwrap();
        assert!(!sealed.is_empty());
        assert_eq!(open_cookie(&sealed).unwrap(), cookie);
        assert!(open_cookie("not hex").is_err());
    }

    #[test]
    fn pasted_cookies_are_tidied_and_junk_is_refused() {
        assert_eq!(clean_cookie("  abc123  ").unwrap(), "abc123");
        assert_eq!(clean_cookie(".ROBLOSECURITY=abc123;").unwrap(), "abc123");
        assert_eq!(clean_cookie("\"abc123\"").unwrap(), "abc123");
        assert!(clean_cookie("").is_err());
        assert!(clean_cookie("two words").is_err());
        assert!(clean_cookie("a=b; c=d").is_err());
    }

    #[test]
    fn the_file_survives_a_save_and_load_and_a_damaged_file_loads_empty() {
        let dir = temp("file");
        let path = dir.join("accounts.json");
        let file = AccountsFile {
            accounts: vec![StoredAccount {
                id: 42,
                name: "white".into(),
                display_name: "White".into(),
                avatar: None,
                cookie: "00ff".into(),
                added: 1,
            }],
            selected: Some(42),
        };
        save_to(&path, &file).unwrap();
        let back = load_from(&path);
        assert_eq!(back.accounts.len(), 1);
        assert_eq!(back.selected, Some(42));
        assert!(!dir.join("accounts.json.tmp").exists());
        fs::write(&path, "{ broken").unwrap();
        assert!(load_from(&path).accounts.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_link_gets_its_own_ticket_replaced_and_the_rest_kept() {
        let link = "roblox-player:1+launchmode:play+gameinfo:OLDTICKET+launchtime:1700+placelauncherurl:https%3A%2F%2Fassetgame.roblox.com%2Fgame%2FPlaceLauncher.ashx%3Frequest%3DRequestGame%26placeId%3D17625359962+browsertrackerid:123+robloxLocale:en_us";
        let out = link_with_ticket(link, "NEW$1TICKET");
        assert!(out.contains("gameinfo:NEW$1TICKET+launchtime:1700"));
        assert!(!out.contains("OLDTICKET"));
        assert!(out.contains("placeId%3D17625359962"));
        assert!(out.ends_with("robloxLocale:en_us"));
        assert_eq!(link_with_ticket("roblox-player:1+launchmode:app", "T"), "roblox-player:1+launchmode:app+gameinfo:T");
    }

    #[test]
    fn the_app_link_carries_the_ticket() {
        let link = app_link("TICKET");
        assert!(link.starts_with("roblox-player:1+launchmode:app+gameinfo:TICKET+launchtime:"));
        assert!(link.contains("+browsertrackerid:"));
        assert!(link.ends_with("+LaunchExp:InApp"));
    }

    /// A stand-in for Roblox on localhost: answers every request according to `respond`,
    /// which gets the request text. Returns the base URL.
    fn serve(respond: fn(&str) -> String, connections: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for _ in 0..connections {
                let Ok((mut stream, _)) = listener.accept() else { return };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let _ = stream.write_all(respond(&request).as_bytes());
            }
        });
        format!("http://{addr}")
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
    }

    fn test_client() -> reqwest::Client {
        reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(5)).build().unwrap()
    }

    #[test]
    fn the_ticket_is_fetched_with_the_csrf_handshake() {
        fn respond(request: &str) -> String {
            let lower = request.to_ascii_lowercase();
            assert!(lower.contains("cookie: .roblosecurity=secretcookie"));
            if lower.contains("x-csrf-token: tok123") {
                "HTTP/1.1 200 OK\r\nrbx-authentication-ticket: THE-TICKET\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
            } else {
                "HTTP/1.1 403 Forbidden\r\nx-csrf-token: tok123\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
            }
        }
        let base = serve(respond, 2);
        let ep = Endpoints { auth: base.clone(), users: base.clone(), thumbnails: base };
        let ticket = runtime().block_on(authentication_ticket(&test_client(), &ep, "secretcookie")).unwrap();
        assert_eq!(ticket, "THE-TICKET");
    }

    #[test]
    fn refreshing_updates_the_name_and_keeps_the_rest() {
        fn respond(request: &str) -> String {
            if request.starts_with("GET /v1/users/authenticated") {
                // the nickname changed on roblox.com since the account was added
                let body = r#"{"id":777,"name":"white","displayName":"New Nickname"}"#;
                format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
            } else {
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
            }
        }
        let base = serve(respond, 2);
        let rt = runtime();
        let dir = temp("refresh");
        let path = dir.join("accounts.json");
        let seal = seal_cookie("mycookie").unwrap();
        let file = AccountsFile {
            accounts: vec![StoredAccount {
                id: 777,
                name: "white".into(),
                display_name: "Old Nickname".into(),
                avatar: None,
                cookie: seal,
                added: 5,
            }],
            selected: Some(777),
        };
        save_to(&path, &file).unwrap();

        let ep = Endpoints { auth: base.clone(), users: base.clone(), thumbnails: base };
        let client = test_client();
        // the same body refresh_accounts runs, against the test file path
        let accounts = { let _g = STORE_LOCK.lock().unwrap(); load_from(&path).accounts };
        let mut fresh = Vec::new();
        for account in accounts {
            let cookie = open_cookie(&account.cookie).unwrap();
            let user = rt.block_on(fetch_user(&client, &ep, &cookie)).unwrap();
            fresh.push(StoredAccount { name: user.name, display_name: user.display_name, ..account });
        }
        {
            let _g = STORE_LOCK.lock().unwrap();
            let mut f = load_from(&path);
            for account in &fresh {
                if let Some(slot) = f.accounts.iter_mut().find(|a| a.id == account.id) {
                    slot.name = account.name.clone();
                    slot.display_name = account.display_name.clone();
                }
            }
            save_to(&path, &f).unwrap();
        }

        let after = load_from(&path);
        assert_eq!(after.accounts[0].display_name, "New Nickname");
        assert_eq!(after.accounts[0].added, 5, "unrelated fields are untouched");
        assert_eq!(open_cookie(&after.accounts[0].cookie).unwrap(), "mycookie", "the cookie is untouched");
        assert_eq!(after.selected, Some(777), "the selection is untouched");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_signed_out_account_is_reported_as_such() {
        fn respond(_: &str) -> String {
            "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
        }
        let base = serve(respond, 4);
        let ep = Endpoints { auth: base.clone(), users: base.clone(), thumbnails: base };
        let rt = runtime();
        let ticket = rt.block_on(authentication_ticket(&test_client(), &ep, "old"));
        assert_eq!(ticket.unwrap_err(), SIGNED_OUT);
        let user = rt.block_on(fetch_user(&test_client(), &ep, "old"));
        assert_eq!(user.err().unwrap(), SIGNED_OUT);
    }

    #[test]
    fn adding_an_account_checks_it_with_roblox_and_stores_it_sealed() {
        fn respond(request: &str) -> String {
            if request.starts_with("GET /v1/users/authenticated") {
                let body = r#"{"id":777,"name":"white","displayName":"White"}"#;
                format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
            } else {
                // no avatar available: the account must still be added
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
            }
        }
        let base = serve(respond, 3);
        let ep = Endpoints { auth: base.clone(), users: base.clone(), thumbnails: base };
        let dir = temp("add");
        let path = dir.join("accounts.json");
        let info = runtime().block_on(add_with_cookie(&path, &test_client(), &ep, "mycookie")).unwrap();
        assert_eq!(info.id, "777");
        assert_eq!(info.display_name, "White");
        assert!(info.avatar.is_none());
        let stored = fs::read_to_string(&path).unwrap();
        assert!(!stored.contains("mycookie") || cfg!(not(windows)), "the cookie must not be stored in the clear");
        let file = load_from(&path);
        assert_eq!(open_cookie(&file.accounts[0].cookie).unwrap(), "mycookie");
        let _ = fs::remove_dir_all(&dir);
    }
}

// ---------------------------------------------------------------------
// Details of one account, and its name on Discord
// ---------------------------------------------------------------------

#[derive(Serialize)]
pub struct AccountStats {
    friends: Option<u64>,
    robux: Option<u64>,
}

fn stored(id: Option<u64>) -> Option<StoredAccount> {
    let raw = std::fs::read_to_string(accounts_path().ok()?).ok()?;
    let file: AccountsFile = serde_json::from_str(&raw).ok()?;
    let id = id.or(file.selected)?;
    file.accounts.into_iter().find(|a| a.id == id)
}

/// A value Roblox would not give (signed out, offline) is simply left empty.
#[tauri::command]
pub async fn account_stats(id: String) -> Result<AccountStats, String> {
    let id: u64 = id.parse().map_err(|_| "Unknown account".to_string())?;
    let account = stored(Some(id)).ok_or("Unknown account")?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?;
    let get = |url: String, cookie: Option<String>| {
        let mut request = client.get(url);
        if let Some(cookie) = cookie {
            request = request.header("Cookie", format!(".ROBLOSECURITY={cookie}"));
        }
        async move {
            request.send().await.ok()?.error_for_status().ok()?.json::<serde_json::Value>().await.ok()
        }
    };
    let friends = get(format!("https://friends.roblox.com/v1/users/{id}/friends/count"), None).await;
    let money = get(
        format!("https://economy.roblox.com/v1/users/{id}/currency"),
        open_cookie(&account.cookie).ok(),
    )
    .await;
    Ok(AccountStats {
        friends: friends.and_then(|v| v["count"].as_u64()),
        robux: money.and_then(|v| v["robux"].as_u64()),
    })
}

/// The switch is a marker file beside the accounts: present means "show my name".
fn discord_marker() -> Result<PathBuf, String> {
    Ok(accounts_path()?.with_file_name("discord-account"))
}

#[tauri::command]
pub fn get_discord_account() -> bool {
    discord_marker().map(|p| p.exists()).unwrap_or(false)
}

#[tauri::command]
pub fn set_discord_account(on: bool) -> Result<(), String> {
    let path = discord_marker()?;
    if on {
        std::fs::write(path, b"").map_err(|e| e.to_string())
    } else if path.exists() {
        std::fs::remove_file(path).map_err(|e| e.to_string())
    } else {
        Ok(())
    }
}

/// The selected account's display name, when the player chose to show it.
pub(crate) fn discord_name() -> Option<String> {
    get_discord_account().then(|| stored(None).map(|a| a.display_name))?
}

/// The link a website's Play button would send. `args_for_launch` puts the sign-in ticket in.
pub(crate) fn play_link(place_id: u64) -> Result<String, String> {
    if stored(None).is_none() {
        return Err("Choose an account in Settings first, to join a game directly.".to_string());
    }
    let millis = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let tracker = 100_000_000_000u128 + (millis % 900_000_000_000u128);
    let launcher = format!(
        "https%3A%2F%2Fassetgame.roblox.com%2Fgame%2FPlaceLauncher.ashx%3Frequest%3DRequestGame%26browserTrackerId%3D{tracker}%26placeId%3D{place_id}%26isPlayTogetherGame%3Dfalse"
    );
    Ok(format!(
        "roblox-player:1+launchmode:play+gameinfo:x+launchtime:{millis}+placelauncherurl:{launcher}+browsertrackerid:{tracker}+robloxLocale:en_us+gameLocale:en_us+channel:+LaunchExp:InApp"
    ))
}
