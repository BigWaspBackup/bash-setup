//! Script catalog, license and install. Talks to the same premium API as the
//! Simba launcher and writes scripts to `Scripts\bigaussie`, so copies already
//! installed there show up here.

use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use reqwest::blocking::Client;
use serde_json::Value;

use crate::{download, log::log_line, paths::SimbaPaths, versions::PREMIUM_API};

const USER_AGENT: &str = "B.A.S.H-Launcher";

#[derive(Debug, Clone)]
pub struct RemoteScript {
    pub id: String,
    pub name: String,
    pub description: String,
    pub file_name: String,
    pub revision: i64,
    pub kind: String,
    pub entitled: bool,
    /// Discounted on the store right now.
    pub on_sale: bool,
    pub discount_pct: u32,
    pub price_usd: Option<f64>,
    pub list_price_usd: Option<f64>,
    pub activities: Vec<String>,
    /// Extra behaviour bundled into the script, such as `farm_runs` and `birdhouses`.
    pub features: Vec<String>,
    /// ISO end of this script's subscription. Empty when the grant has no date.
    pub expires_at: String,
    /// This license includes the script with no end date.
    pub lifetime: bool,
}

#[derive(Debug, Clone)]
pub struct ScriptEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub file_name: String,
    pub revision: i64,
    pub kind: String,
    pub entitled: bool,
    /// Discounted on the store right now.
    pub on_sale: bool,
    pub discount_pct: u32,
    pub price_usd: Option<f64>,
    pub list_price_usd: Option<f64>,
    pub activities: Vec<String>,
    /// Extra behaviour bundled into the script, such as `farm_runs` and `birdhouses`.
    pub features: Vec<String>,
    /// ISO end of this script's subscription. Empty when the grant has no date.
    pub expires_at: String,
    /// This license includes the script with no end date.
    pub lifetime: bool,
    pub local_path: Option<PathBuf>,
    pub local_revision: Option<i64>,
}

impl ScriptEntry {
    pub fn installed(&self) -> bool {
        self.local_path.is_some()
    }

    pub fn update_available(&self) -> bool {
        match (self.local_revision, self.revision) {
            (Some(local), remote) if remote > 0 && local < remote => true,
            _ => false,
        }
    }

    /// On sale, and this license does not already include it.
    pub fn for_sale(&self) -> bool {
        self.on_sale && !self.entitled
    }

    /// Farm runs, birdhouse runs, or both, when this script includes them alongside its main activity.
    pub fn included_runs(&self) -> Option<&'static str> {
        let farm = self.features.iter().any(|feature| feature == "farm_runs");
        let birdhouses = self.features.iter().any(|feature| feature == "birdhouses");
        match (farm, birdhouses) {
            (true, true) => Some("Includes farm and birdhouse runs."),
            (true, false) => Some("Includes farm runs."),
            (false, true) => Some("Includes birdhouse runs."),
            (false, false) => None,
        }
    }

    /// Store price. Free and Full scripts are not sold at the catalog amount, so they have no price here.
    pub fn shows_price(&self) -> bool {
        self.kind != "free"
            && self.kind != "full"
            && self.price_usd.is_some_and(|price| price > 0.0)
    }

    pub fn state_label(&self) -> &'static str {
        if !self.installed() {
            "not installed"
        } else if self.update_available() {
            "update available"
        } else {
            "installed"
        }
    }

    /// Days left on a Premium, Full, or Testing sub. Lifetime when the grant has no end date.
    pub fn subscription_left(&self, today: (i32, u32, u32)) -> Option<SubscriptionLeft> {
        if !self.entitled || !matches!(self.kind.as_str(), "premium" | "full" | "testing") {
            return None;
        }
        let iso = self.expires_at.trim();
        if iso.is_empty() {
            return self.lifetime.then_some(SubscriptionLeft::Lifetime);
        }
        match calendar_days_until(iso, today) {
            Some(days) if days < 0 => Some(SubscriptionLeft::Expired),
            Some(0) => Some(SubscriptionLeft::EndsToday),
            Some(1) => Some(SubscriptionLeft::OneDay),
            Some(days) => Some(SubscriptionLeft::Days(days)),
            None => None,
        }
    }

    /// Hover text for the subscription label, such as "Expires 02-12-2026".
    pub fn expiry_hover(&self) -> Option<String> {
        let iso = self.expires_at.trim();
        if iso.len() >= 10 && iso.as_bytes().get(4) == Some(&b'-') && iso.as_bytes().get(7) == Some(&b'-') {
            return Some(format!("Expires {}-{}-{}", &iso[8..10], &iso[5..7], &iso[0..4]));
        }
        self.lifetime.then(|| "No end date".to_string())
    }
}

/// How long a script subscription still has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubscriptionLeft {
    Lifetime,
    Expired,
    EndsToday,
    OneDay,
    Days(i64),
}

impl SubscriptionLeft {
    pub fn is_lifetime(self) -> bool {
        matches!(self, Self::Lifetime)
    }

    /// Short form used on the script list, matching the old launcher caption.
    pub fn short_label(self) -> String {
        match self {
            Self::Lifetime => "lifetime".into(),
            Self::Expired => "expired".into(),
            Self::EndsToday => "ends today".into(),
            Self::OneDay => "1d left".into(),
            Self::Days(days) => format!("{days}d left"),
        }
    }

    /// Longer form used beside the selected script name.
    pub fn long_label(self) -> String {
        match self {
            Self::Lifetime => "lifetime".into(),
            Self::Expired => "expired".into(),
            Self::EndsToday => "ends today".into(),
            Self::OneDay => "1 day left".into(),
            Self::Days(days) => format!("{days} days left"),
        }
    }
}

/// Local calendar date as year, month, day.
pub fn today_local() -> (i32, u32, u32) {
    let mut now = LocalSystemTime {
        year: 0,
        month: 0,
        day_of_week: 0,
        day: 0,
        hour: 0,
        minute: 0,
        second: 0,
        milliseconds: 0,
    };
    unsafe { GetLocalTime(&mut now) };
    (now.year as i32, now.month as u32, now.day as u32)
}

#[repr(C)]
struct LocalSystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLocalTime(time: *mut LocalSystemTime);
}

/// Whole calendar days from `today` until the ISO date. Negative when that date is in the past.
fn calendar_days_until(iso: &str, today: (i32, u32, u32)) -> Option<i64> {
    let (year, month, day) = parse_ymd(iso)?;
    Some(days_from_civil(year, month, day) - days_from_civil(today.0, today.1, today.2))
}

fn parse_ymd(iso: &str) -> Option<(i32, u32, u32)> {
    let iso = iso.trim();
    if iso.len() < 10 {
        return None;
    }
    let bytes = iso.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i32 = iso[0..4].parse().ok()?;
    let month: u32 = iso[5..7].parse().ok()?;
    let day: u32 = iso[8..10].parse().ok()?;
    if !(2000..3000).contains(&year) || !valid_ymd(year, month, day) {
        return None;
    }
    Some((year, month, day))
}

fn valid_ymd(year: i32, month: u32, day: u32) -> bool {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=max).contains(&day)
}

/// Days since 1970-01-01. Howard Hinnant's `days_from_civil`.
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let mut y = year as i64;
    let m = month as i64;
    let d = day as i64;
    if m <= 2 {
        y -= 1;
    }
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy as u64;
    era * 146097 + doe as i64 - 719468
}

#[derive(Debug, Clone)]
pub struct CatalogSnapshot {
    pub scripts: Vec<RemoteScript>,
    pub license_status: String,
}

#[derive(Debug, Clone)]
pub struct ChangelogEntry {
    pub revision: Option<i64>,
    pub notes: String,
    pub at: String,
}

pub struct LauncherConfig {
    pub license_key: String,
    pub install_id: String,
}

pub fn load_config(path: &Path) -> LauncherConfig {
    let mut license_key = String::new();
    let mut install_id = String::new();
    if let Ok(text) = fs::read_to_string(path) {
        if let Ok(value) = serde_json::from_str::<Value>(&text) {
            if let Some(s) = value.get("license_key").and_then(|v| v.as_str()) {
                license_key = s.trim().to_string();
            }
            if let Some(s) = value.get("install_id").and_then(|v| v.as_str()) {
                install_id = s.trim().to_string();
            }
        }
    }
    if install_id.is_empty() {
        install_id = new_install_id();
    }
    LauncherConfig { license_key, install_id }
}

/// Writes the key and install id without dropping other keys the Simba
/// launcher stores in the same file.
pub fn save_config(path: &Path, license_key: &str, install_id: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
    }
    let mut value = fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
    let obj = value.as_object_mut().ok_or("Launcher config is not a JSON object.")?;
    let key = license_key.trim();
    if key.is_empty() {
        obj.remove("license_key");
    } else {
        obj.insert("license_key".into(), Value::String(key.to_string()));
    }
    obj.insert("install_id".into(), Value::String(install_id.to_string()));
    let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| format!("Could not save the license: {e}"))
}

pub fn fetch_catalog(license_key: &str, install_id: &str) -> Result<CatalogSnapshot, String> {
    let client = download::client(USER_AGENT)?;
    let body = get_json(&client, &format!("{PREMIUM_API}/v1/catalog"), None, install_id)?;
    let mut scripts = parse_scripts(&body, false)?;
    scripts.retain(|s| !s.file_name.is_empty());

    let license_status = if license_key.trim().is_empty() {
        "No license key saved. Purchase from the BASH store or Discord.".to_string()
    } else {
        match get_json(&client, &format!("{PREMIUM_API}/v1/me"), Some(license_key.trim()), install_id) {
            Ok(me) => apply_entitlements(&mut scripts, &me),
            Err(e) => e,
        }
    };

    scripts.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(CatalogSnapshot { scripts, license_status })
}

/// Public changelog for one script. Newest entry first.
pub fn fetch_changelog(script_id: &str) -> Result<Vec<ChangelogEntry>, String> {
    let client = download::client(USER_AGENT)?;
    let url = format!("{PREMIUM_API}/v1/scripts/{script_id}/changelog");
    let response = client
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .send()
        .map_err(|e| format!("Could not load the changelog: {e}"))?;
    let status = response.status();
    let text = response.text().map_err(|e| format!("Bad changelog response: {e}"))?;
    if status.as_u16() == 404 {
        return Err("No changelog for this script.".into());
    }
    if !status.is_success() {
        return Err(format!("Changelog returned HTTP {status}."));
    }
    let body: Value = serde_json::from_str(&text).map_err(|_| "Changelog could not be read.".to_string())?;
    let entries = body.get("entries").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut out = Vec::new();
    for entry in entries {
        let notes = entry.get("notes").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        if notes.is_empty() {
            continue;
        }
        out.push(ChangelogEntry {
            revision: entry.get("revision").and_then(|v| v.as_i64()),
            notes,
            at: entry.get("at").and_then(|v| v.as_str()).unwrap_or("").trim().to_string(),
        });
    }
    Ok(out)
}

/// Result of opening Discord in the browser and waiting for the license key.
#[derive(Debug, Clone)]
pub enum DiscordLogin {
    Ready { key: String, username: String },
    NoLicense { username: String },
    Cancelled,
    TimedOut,
    Failed(String),
}

/// Opens Discord login in the browser and waits until the API has the key, the
/// user cancels, or three minutes pass. Call this off the UI thread.
pub fn discord_login() -> DiscordLogin {
    let client = match download::client(USER_AGENT) {
        Ok(client) => client,
        Err(error) => return DiscordLogin::Failed(error),
    };
    let started = match post_json(&client, &format!("{PREMIUM_API}/v1/auth/launcher/start")) {
        Ok(body) => body,
        Err(error) => return DiscordLogin::Failed(error),
    };
    let login_id = started.get("login_id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let url = started.get("url").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if login_id.is_empty() || url.is_empty() {
        return DiscordLogin::Failed("Discord login did not start.".into());
    }
    if !crate::ui::open_url(&url) {
        return DiscordLogin::Failed("Could not open the browser for Discord login.".into());
    }
    for _ in 0..180 {
        thread::sleep(Duration::from_secs(1));
        let body = match get_json(
            &client,
            &format!("{PREMIUM_API}/v1/auth/launcher/{login_id}"),
            None,
            "",
        ) {
            Ok(body) => body,
            Err(_) => continue,
        };
        let status = body.get("status").and_then(|v| v.as_str()).unwrap_or("");
        let username = body.get("username").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        match status {
            "pending" => {}
            "ready" => {
                let key = body.get("license_key").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                if key.is_empty() {
                    return DiscordLogin::NoLicense { username };
                }
                return DiscordLogin::Ready { key, username };
            }
            "none" => return DiscordLogin::NoLicense { username },
            "denied" => return DiscordLogin::Cancelled,
            "expired" => return DiscordLogin::TimedOut,
            _ => {}
        }
    }
    DiscordLogin::TimedOut
}

pub fn with_local(paths: &SimbaPaths, remote: &[RemoteScript]) -> Vec<ScriptEntry> {
    let dir = paths.installed_scripts();
    let mut entries: Vec<ScriptEntry> = remote
        .iter()
        .map(|script| {
            let path = dir.join(&script.file_name);
            let (local_path, local_revision) = if path.is_file() {
                (Some(path.clone()), read_revision(&path))
            } else {
                (None, None)
            };
            ScriptEntry {
                id: script.id.clone(),
                name: script.name.clone(),
                description: script.description.clone(),
                file_name: script.file_name.clone(),
                revision: script.revision,
                kind: script.kind.clone(),
                entitled: script.entitled,
                on_sale: script.on_sale,
                discount_pct: script.discount_pct,
                price_usd: script.price_usd,
                list_price_usd: script.list_price_usd,
                activities: script.activities.clone(),
                features: script.features.clone(),
                expires_at: script.expires_at.clone(),
                lifetime: script.lifetime,
                local_path,
                local_revision,
            }
        })
        .collect();

    let known: Vec<String> = entries.iter().map(|e| e.file_name.to_lowercase()).collect();
    if let Ok(read) = fs::read_dir(&dir) {
        for item in read.flatten() {
            let path = item.path();
            if path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("simba")) != Some(true) {
                continue;
            }
            let file_name = item.file_name().to_string_lossy().to_string();
            if known.iter().any(|k| k == &file_name.to_lowercase()) {
                continue;
            }
            if file_name.to_lowercase().contains("launcher") {
                continue;
            }
            let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or(file_name.clone());
            entries.push(ScriptEntry {
                id: format!("local:{file_name}"),
                name,
                description: "Installed on this computer. It is not in the current catalog.".to_string(),
                file_name,
                revision: 0,
                kind: "local".into(),
                entitled: true,
                on_sale: false,
                discount_pct: 0,
                price_usd: None,
                list_price_usd: None,
                activities: Vec::new(),
                features: Vec::new(),
                expires_at: String::new(),
                lifetime: false,
                local_revision: read_revision(&path),
                local_path: Some(path),
            });
        }
    }
    entries.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    entries
}

pub fn download_script(script: &ScriptEntry, paths: &SimbaPaths, license_key: &str, install_id: &str) -> Result<PathBuf, String> {
    if script.id.starts_with("local:") {
        return Err("This script is already on disk.".into());
    }
    if script.kind != "free" && !script.entitled {
        return Err(format!("\"{}\" needs an active license key. Enter it above and press Save.", script.name));
    }
    let dir = paths.installed_scripts();
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let dest = dir.join(&script.file_name);
    let temp = dir.join(format!("{}.download", script.file_name));
    let url = format!("{PREMIUM_API}/v1/scripts/{}/download", script.id);
    let key = if script.kind == "free" { None } else { Some(license_key.trim()) };
    if key == Some("") {
        return Err("Enter a license key and press Save before installing this script.".into());
    }

    log_line(&format!("download script {} -> {}", script.name, dest.display()));
    let client = download::client(USER_AGENT)?;
    let mut request = client
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .header("X-Install-Id", install_id);
    if let Some(key) = key {
        request = request.header("X-License-Key", key);
    }
    let mut response = request.send().map_err(|e| format!("Download failed: {e}"))?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().unwrap_or_default();
        let _ = fs::remove_file(&temp);
        if body.contains("license_expired") {
            return Err(format!("License expired. \"{}\" was not changed.", script.name));
        }
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err(format!("License rejected for \"{}\". The local copy was kept.", script.name));
        }
        return Err(format!("Download of \"{}\" failed (HTTP {}).", script.name, status));
    }
    {
        let mut file = fs::File::create(&temp).map_err(|e| format!("Could not write {}: {e}", temp.display()))?;
        std::io::copy(&mut response, &mut file).map_err(|e| format!("Download of \"{}\" failed: {e}", script.name))?;
        file.flush().ok();
    }
    if dest.exists() {
        fs::remove_file(&dest).map_err(|e| {
            let _ = fs::remove_file(&temp);
            format!("Could not replace {}: {e}", dest.display())
        })?;
    }
    fs::rename(&temp, &dest).map_err(|e| format!("Could not save {}: {e}", dest.display()))?;
    Ok(dest)
}

pub struct ScriptUpdateResult {
    pub updated: Vec<String>,
    pub failed: Vec<String>,
}

/// Download a newer copy of each installed script the current license can use.
pub fn update_installed_scripts(paths: &SimbaPaths, mut status: impl FnMut(&str)) -> Result<ScriptUpdateResult, String> {
    let config = load_config(&paths.launcher_config());
    let snapshot = fetch_catalog(&config.license_key, &config.install_id)?;
    let entries = with_local(paths, &snapshot.scripts);
    let mut updated = Vec::new();
    let mut failed = Vec::new();
    for script in entries {
        if !script.update_available() {
            continue;
        }
        if script.kind != "free" && !script.entitled {
            continue;
        }
        status(&script.name);
        match download_script(&script, paths, &config.license_key, &config.install_id) {
            Ok(_) => updated.push(script.name),
            Err(error) => failed.push(error),
        }
    }
    Ok(ScriptUpdateResult { updated, failed })
}

fn get_json(client: &Client, url: &str, license_key: Option<&str>, install_id: &str) -> Result<Value, String> {
    let mut request = client
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .header("X-Install-Id", install_id);
    if let Some(key) = license_key {
        request = request.header("X-License-Key", key);
    }
    let response = request.send().map_err(|e| format!("Could not reach the script catalog: {e}"))?;
    let status = response.status();
    let text = response.text().map_err(|e| format!("Bad response from the catalog: {e}"))?;
    if status.as_u16() == 401 || status.as_u16() == 403 {
        if text.contains("license_expired") {
            return Err("License expired. Premium installs are unavailable until it is renewed.".into());
        }
        return Err("License key was rejected. Check it and press Save.".into());
    }
    if !status.is_success() {
        return Err(format!("Script catalog returned HTTP {status}."));
    }
    serde_json::from_str(&text).map_err(|_| "Script catalog returned data that could not be read.".into())
}

fn post_json(client: &Client, url: &str) -> Result<Value, String> {
    let response = client
        .post(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .send()
        .map_err(|e| format!("Could not reach Discord login: {e}"))?;
    let status = response.status();
    let text = response.text().map_err(|e| format!("Bad response from Discord login: {e}"))?;
    if !status.is_success() {
        return Err(format!("Discord login returned HTTP {status}."));
    }
    serde_json::from_str(&text).map_err(|_| "Discord login returned data that could not be read.".into())
}

fn parse_scripts(body: &Value, entitled: bool) -> Result<Vec<RemoteScript>, String> {
    let items = body
        .get("scripts")
        .and_then(|v| v.as_array())
        .ok_or("Script catalog has no script list.")?;
    let mut out = Vec::new();
    for item in items {
        if item.get("is_launcher").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        if id.is_empty() {
            continue;
        }
        let path = item
            .get("path")
            .and_then(|v| v.as_str())
            .or_else(|| item.get("url").and_then(|v| v.as_str()))
            .unwrap_or("");
        let file_name = file_name_from_path(path);
        let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let name = if name.is_empty() {
            file_name.trim_end_matches(".simba").to_string()
        } else {
            name
        };
        if name.to_lowercase().contains("launcher") || file_name.to_lowercase().contains("launcher") {
            continue;
        }
        let kind = item.get("type").and_then(|v| v.as_str()).unwrap_or("premium").to_lowercase();
        let (on_sale, discount_pct) = parse_sale(item);
        let (price_usd, list_price_usd) = parse_prices(item);
        out.push(RemoteScript {
            id,
            name,
            description: item.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            file_name,
            revision: item.get("revision").and_then(|v| v.as_i64()).unwrap_or(1),
            entitled: entitled || kind == "free",
            kind,
            on_sale,
            discount_pct,
            price_usd,
            list_price_usd,
            activities: parse_activities(item),
            features: parse_features(item),
            expires_at: String::new(),
            lifetime: false,
        });
    }
    Ok(out)
}

fn apply_entitlements(scripts: &mut [RemoteScript], me: &Value) -> String {
    if me.get("valid").and_then(|v| v.as_bool()) == Some(false) {
        let err = me.get("error").and_then(|v| v.as_str()).unwrap_or("invalid");
        return format!("License was not accepted ({err}).");
    }
    let script_expires = me.get("script_expires").and_then(|v| v.as_object());
    let shared = expiry_from_value(me.get("expires_at"));
    let mut grants: HashMap<String, GrantExpiry> = HashMap::new();
    if let Some(items) = me.get("scripts").and_then(|v| v.as_array()) {
        for item in items {
            let Some(id) = item.get("id").and_then(|v| v.as_str()).map(str::trim).filter(|id| !id.is_empty()) else {
                continue;
            };
            let expiry = if item.get("expires_at").is_some() {
                expiry_from_value(item.get("expires_at"))
            } else if let Some(value) = script_expires.and_then(|map| map.get(id)) {
                expiry_from_value(Some(value))
            } else {
                shared.clone()
            };
            grants.insert(id.to_string(), expiry);
        }
    }
    for script in scripts.iter_mut() {
        let Some(grant) = grants.get(&script.id) else {
            continue;
        };
        script.entitled = true;
        match grant {
            GrantExpiry::Dated(iso) => {
                script.expires_at = iso.clone();
                script.lifetime = false;
            }
            GrantExpiry::Lifetime | GrantExpiry::Missing => {
                script.expires_at.clear();
                script.lifetime = true;
            }
        }
    }
    let expires = me.get("expires_at").and_then(|v| v.as_str()).unwrap_or("").trim();
    if expires.is_empty() || expires == "null" {
        "License accepted.".to_string()
    } else {
        format!("License accepted. Expires {}.", &expires[..expires.len().min(10)])
    }
}

#[derive(Debug, Clone)]
enum GrantExpiry {
    Dated(String),
    Lifetime,
    Missing,
}

fn expiry_from_value(value: Option<&Value>) -> GrantExpiry {
    match value {
        None => GrantExpiry::Missing,
        Some(Value::Null) => GrantExpiry::Lifetime,
        Some(Value::String(text)) => {
            let text = text.trim();
            if text.is_empty() || text.eq_ignore_ascii_case("null") {
                GrantExpiry::Lifetime
            } else {
                GrantExpiry::Dated(text.to_string())
            }
        }
        _ => GrantExpiry::Missing,
    }
}

fn parse_prices(item: &Value) -> (Option<f64>, Option<f64>) {
    let price = positive_amount(item.get("price_usd"));
    let list = positive_amount(item.get("list_price_usd"));
    (price, list)
}

fn positive_amount(value: Option<&Value>) -> Option<f64> {
    value.and_then(|v| v.as_f64()).filter(|amount| amount.is_finite() && *amount > 0.0)
}

/// A script is on sale when the catalog says so and the discounted price is below the list price.
fn parse_sale(item: &Value) -> (bool, u32) {
    let flagged = item.get("on_sale").and_then(|v| v.as_bool()).unwrap_or(false);
    let pct = item.get("discount_pct").and_then(|v| v.as_u64()).unwrap_or(0).min(100) as u32;
    let list = item.get("list_price_usd").and_then(|v| v.as_f64());
    let price = item.get("price_usd").and_then(|v| v.as_f64());
    let discounted = match (list, price) {
        (Some(list), Some(price)) => list > price,
        _ => flagged,
    };
    (flagged && discounted, pct)
}

fn parse_features(item: &Value) -> Vec<String> {
    let mut features = Vec::new();
    let raw: Vec<String> = match item.get("features") {
        Some(Value::Array(items)) => items.iter().filter_map(|value| value.as_str()).map(|value| value.to_string()).collect(),
        Some(Value::String(value)) => value.split(|c: char| c == ',' || c == '|' || c == ';').map(|value| value.to_string()).collect(),
        _ => Vec::new(),
    };
    for value in raw {
        let lower = value.trim().to_lowercase();
        let id = match lower.as_str() {
            "farm" | "farming" | "farm_run" | "farmruns" | "farming_run" | "farming_runs" | "farm_runs" => "farm_runs",
            "bird" | "birds" | "birdhouse" | "birdhouse_run" | "birdhouse_runs" | "bh" | "bh_runs" | "birdhouses" => {
                "birdhouses"
            }
            _ => continue,
        };
        if !features.iter().any(|saved: &String| saved == id) {
            features.push(id.to_string());
        }
    }
    features
}

fn parse_activities(item: &Value) -> Vec<String> {
    match item.get("activities") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|value| value.as_str())
            .map(|value| value.trim().to_lowercase())
            .filter(|value| !value.is_empty())
            .collect(),
        Some(Value::String(value)) => value
            .split(|c: char| c == ',' || c.is_whitespace())
            .map(|value| value.trim().to_lowercase())
            .filter(|value| !value.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn file_name_from_path(path: &str) -> String {
    let path = path.trim().replace('\\', "/").replace("%20", " ");
    let name = path.rsplit('/').next().unwrap_or("").trim().to_string();
    if name.is_empty() || name.ends_with('/') {
        return String::new();
    }
    if name.to_lowercase().ends_with(".simba") {
        name
    } else {
        format!("{name}.simba")
    }
}

pub fn read_revision(path: &Path) -> Option<i64> {
    let text = fs::read_to_string(path).ok()?;
    let head = &text[..text.len().min(8192)];
    let marker = "SCRIPT_REVISION";
    let idx = head.find(marker)?;
    let rest = &head[idx + marker.len()..];
    let digits: String = rest
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

#[link(name = "advapi32")]
extern "system" {
    /// RtlGenRandom. Fills the buffer with OS random bytes.
    fn SystemFunction036(random_buffer: *mut u8, random_buffer_length: u32) -> u8;
}

/// The RuneLite profile name is the first 10 hex digits of this id, and the
/// profile number is a hash of the first 12. Those digits have to come from
/// random bytes. A clock value only fills the low ~61 bits, so putting the
/// clock in front made every fresh profile `0000000000`.
fn new_install_id() -> String {
    let mut bytes = [0u8; 16];
    let filled = unsafe { SystemFunction036(bytes.as_mut_ptr(), bytes.len() as u32) != 0 };
    if !filled || bytes[..6].iter().all(|byte| *byte == 0) {
        bytes = fallback_install_bytes();
    }
    // UUID version 4 sits at byte 6, after the 12 hex digits the profile uses.
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

fn fallback_install_bytes() -> [u8; 16] {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1);
    let pid = std::process::id() as u128;
    let addr = &nanos as *const u128 as u128;
    let mut mixed = nanos
        ^ pid.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ addr.rotate_left(17)
        ^ 0x6a4e_9c1d_33b7_0e55_a13c_88f2_19de_4b07;
    mixed ^= mixed >> 47;
    mixed = mixed.wrapping_mul(0xC2B2_AE3D_27D4_EB4F_1656_67B1_9E37_79B9);
    mixed ^= mixed >> 64;
    if mixed >> 64 == 0 {
        mixed |= mixed.wrapping_mul(0x9E37_79B9_7F4A_7C15) << 64;
    }
    mixed.to_be_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_install_id_makes_a_unique_profile_name() {
        let mut names = std::collections::HashSet::new();
        for _ in 0..8 {
            let id = new_install_id();
            let (name, profile_id) = crate::profile::profile_identity(&id);
            assert_eq!(name.len(), 10);
            assert!(name.chars().all(|c| c.is_ascii_hexdigit()));
            assert_ne!(name, "0000000000");
            assert!(profile_id > 0);
            names.insert(name);
        }
        assert_eq!(names.len(), 8);
    }

    #[test]
    fn parses_catalog_and_skips_the_launcher() {
        let body = serde_json::json!({
            "scripts": [
                {"id": "1", "name": "AIO Agility", "description": "runs", "path": "AIO Agility.simba", "revision": 20, "type": "premium", "is_launcher": false, "activities": ["agility"]},
                {"id": "2", "name": "Launcher", "path": "bash-launcher.simba", "type": "free", "is_launcher": true}
            ]
        });
        let scripts = parse_scripts(&body, false).unwrap();
        assert_eq!(scripts.len(), 1);
        assert_eq!(scripts[0].file_name, "AIO Agility.simba");
        assert!(!scripts[0].entitled);
        assert_eq!(scripts[0].kind, "premium");
        assert_eq!(scripts[0].activities, vec!["agility".to_string()]);
        assert!(!scripts[0].on_sale);
    }

    #[test]
    fn sale_needs_a_lower_price() {
        let body = serde_json::json!({
            "scripts": [
                {"id": "1", "name": "On sale", "path": "a.simba", "type": "premium", "on_sale": true, "discount_pct": 20, "list_price_usd": 10.0, "price_usd": 8.0},
                {"id": "2", "name": "Full price", "path": "b.simba", "type": "premium", "on_sale": true, "list_price_usd": 10.0, "price_usd": 10.0}
            ]
        });
        let scripts = parse_scripts(&body, false).unwrap();
        assert!(scripts[0].on_sale);
        assert_eq!(scripts[0].discount_pct, 20);
        assert_eq!(scripts[0].price_usd, Some(8.0));
        assert_eq!(scripts[0].list_price_usd, Some(10.0));
        assert!(!scripts[1].on_sale);
    }

    #[test]
    fn included_runs_come_from_features() {
        let body = serde_json::json!({
            "scripts": [
                {"id": "1", "name": "AIO Agility", "path": "a.simba", "type": "premium", "features": ["farm_runs", "birdhouses"]},
                {"id": "2", "name": "Runs", "path": "b.simba", "type": "free", "features": ["farming"]}
            ]
        });
        let scripts = parse_scripts(&body, false).unwrap();
        assert_eq!(scripts[0].features, vec!["farm_runs".to_string(), "birdhouses".to_string()]);
        assert_eq!(scripts[1].features, vec!["farm_runs".to_string()]);
    }

    #[test]
    fn free_scripts_are_entitled_without_a_key() {
        let body = serde_json::json!({
            "scripts": [{"id": "9", "name": "Free Agility", "path": "Free Agility.simba", "type": "free", "revision": 3}]
        });
        let scripts = parse_scripts(&body, false).unwrap();
        assert!(scripts[0].entitled);
    }

    #[test]
    fn subscription_days_follow_the_calendar() {
        let today = (2026, 12, 1);
        let dated = sample("premium", true, "2026-12-13T00:00:00.000Z", false);
        assert_eq!(dated.subscription_left(today), Some(SubscriptionLeft::Days(12)));
        assert_eq!(dated.subscription_left(today).unwrap().short_label(), "12d left");
        assert_eq!(dated.subscription_left(today).unwrap().long_label(), "12 days left");

        let tomorrow = sample("premium", true, "2026-12-02", false);
        assert_eq!(tomorrow.subscription_left(today), Some(SubscriptionLeft::OneDay));
        assert_eq!(tomorrow.subscription_left(today).unwrap().short_label(), "1d left");
        assert_eq!(tomorrow.subscription_left(today).unwrap().long_label(), "1 day left");

        let today_end = sample("full", true, "2026-12-01T23:59:59Z", false);
        assert_eq!(today_end.subscription_left(today), Some(SubscriptionLeft::EndsToday));

        let past = sample("testing", true, "2026-11-30", false);
        assert_eq!(past.subscription_left(today), Some(SubscriptionLeft::Expired));
        assert_eq!(past.subscription_left(today).unwrap().short_label(), "expired");

        let life = sample("premium", true, "", true);
        assert_eq!(life.subscription_left(today), Some(SubscriptionLeft::Lifetime));
        assert_eq!(life.expiry_hover().as_deref(), Some("No end date"));

        let free = sample("free", true, "", false);
        assert_eq!(free.subscription_left(today), None);
        let locked = sample("premium", false, "2026-12-13", false);
        assert_eq!(locked.subscription_left(today), None);
        assert_eq!(dated.expiry_hover().as_deref(), Some("Expires 13-12-2026"));
        assert_eq!(calendar_days_until("2024-03-01", (2024, 2, 28)), Some(2));
    }

    #[test]
    fn entitlements_keep_each_scripts_expiry() {
        let body = serde_json::json!({
            "scripts": [
                {"id": "1", "name": "Dated", "path": "a.simba", "type": "premium"},
                {"id": "2", "name": "Life", "path": "b.simba", "type": "premium"},
                {"id": "3", "name": "Locked", "path": "c.simba", "type": "premium"},
                {"id": "4", "name": "Mapped", "path": "d.simba", "type": "full"}
            ]
        });
        let mut scripts = parse_scripts(&body, false).unwrap();
        let me = serde_json::json!({
            "valid": true,
            "expires_at": "2026-12-01T00:00:00Z",
            "script_expires": { "4": "2027-01-15T00:00:00Z" },
            "scripts": [
                {"id": "1", "expires_at": "2026-12-20T00:00:00.000Z"},
                {"id": "2", "expires_at": null},
                {"id": "4"}
            ]
        });
        let status = apply_entitlements(&mut scripts, &me);
        assert_eq!(status, "License accepted. Expires 2026-12-01.");
        assert!(scripts[0].entitled);
        assert_eq!(scripts[0].expires_at, "2026-12-20T00:00:00.000Z");
        assert!(!scripts[0].lifetime);
        assert!(scripts[1].entitled && scripts[1].lifetime && scripts[1].expires_at.is_empty());
        assert!(!scripts[2].entitled);
        assert!(scripts[3].entitled);
        assert_eq!(scripts[3].expires_at, "2027-01-15T00:00:00Z");
    }

    fn sample(kind: &str, entitled: bool, expires_at: &str, lifetime: bool) -> ScriptEntry {
        ScriptEntry {
            id: "1".into(),
            name: "AIO".into(),
            description: String::new(),
            file_name: "a.simba".into(),
            revision: 1,
            kind: kind.into(),
            entitled,
            on_sale: false,
            discount_pct: 0,
            price_usd: None,
            list_price_usd: None,
            activities: Vec::new(),
            features: Vec::new(),
            expires_at: expires_at.into(),
            lifetime,
            local_path: None,
            local_revision: None,
        }
    }
}
