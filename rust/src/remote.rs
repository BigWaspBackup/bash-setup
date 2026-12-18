//! Account-page remote control. BASH.exe reports what is running and pulls
//! one command at a time. A screenshot is shown on the account page.
//! Script stats are sent with each check-in. The webhook URL is never uploaded.

use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use crate::{agility, log::log_line, versions::PREMIUM_API};

const USER_AGENT: &str = "B.A.S.H-Launcher";

#[derive(Clone)]
pub struct StatLine {
    pub label: String,
    pub value: String,
}

#[derive(Clone)]
pub struct RunReport {
    pub id: String,
    pub account: String,
    pub script: String,
    pub state: String,
    pub runtime_sec: u64,
    pub stats: Vec<StatLine>,
}

#[derive(Clone, Default)]
pub struct Report {
    pub runs: Vec<RunReport>,
    pub accounts: Vec<String>,
    pub last_account: String,
    pub last_script_id: String,
    pub last_script_name: String,
}

#[derive(Clone)]
pub struct Command {
    pub id: String,
    pub action: String,
    pub run_id: String,
    pub account: String,
}

pub enum Poll {
    /// Wait this long before asking again.
    Wait(Duration),
    Command(Command),
}

#[derive(Deserialize)]
struct PollBody {
    #[serde(default)]
    allowed: bool,
    #[serde(default)]
    blocked: bool,
    command: Option<CommandBody>,
    #[serde(default)]
    retry_after: u64,
    #[serde(default)]
    error: String,
}

#[derive(Deserialize)]
struct CommandBody {
    id: String,
    action: String,
    #[serde(default)]
    run_id: String,
    #[serde(default)]
    account: String,
}

pub fn poll(license_key: &str, install_id: &str, report: &Report) -> Poll {
    let client = match reqwest::blocking::Client::builder().timeout(Duration::from_secs(20)).build() {
        Ok(client) => client,
        Err(error) => {
            log_line(&format!("remote poll client: {error}"));
            return Poll::Wait(Duration::from_secs(60));
        }
    };
    let body = json!({
        "runs": report.runs.iter().map(|run| json!({
            "id": run.id,
            "account": run.account,
            "script": run.script,
            "state": run.state,
            "runtime_sec": run.runtime_sec,
            "stats": run.stats.iter().map(|stat| json!({
                "label": stat.label,
                "value": stat.value,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "accounts": report.accounts,
        "last_script": {
            "account": report.last_account,
            "id": report.last_script_id,
            "name": report.last_script_name,
        },
    });
    let response = client
        .post(format!("{PREMIUM_API}/v1/remote/poll"))
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .header("X-License-Key", license_key)
        .header("X-Install-Id", install_id)
        .body(body.to_string())
        .send();
    let response = match response {
        Ok(response) => response,
        Err(error) => {
            log_line(&format!("remote poll: {error}"));
            return Poll::Wait(Duration::from_secs(60));
        }
    };
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if status.as_u16() == 429 {
        let retry = serde_json::from_str::<PollBody>(&text)
            .ok()
            .map(|body| body.retry_after)
            .filter(|secs| *secs > 0)
            .unwrap_or(60);
        return Poll::Wait(Duration::from_secs(retry.max(5)));
    }
    if !status.is_success() {
        log_line(&format!("remote poll HTTP {}", status.as_u16()));
        return Poll::Wait(Duration::from_secs(60));
    }
    let parsed: PollBody = match serde_json::from_str(&text) {
        Ok(parsed) => parsed,
        Err(_) => return Poll::Wait(Duration::from_secs(60)),
    };
    if parsed.blocked || !parsed.allowed || parsed.error == "install_taken" {
        return Poll::Wait(Duration::from_secs(6 * 60 * 60));
    }
    if let Some(command) = parsed.command {
        return Poll::Command(Command {
            id: command.id,
            action: command.action,
            run_id: command.run_id,
            account: command.account,
        });
    }
    Poll::Wait(Duration::from_secs(8))
}

pub fn ack(license_key: &str, install_id: &str, command_id: &str) {
    let Ok(client) = reqwest::blocking::Client::builder().timeout(Duration::from_secs(15)).build() else {
        return;
    };
    let body = json!({ "command_id": command_id });
    let result = client
        .post(format!("{PREMIUM_API}/v1/remote/ack"))
        .header("User-Agent", USER_AGENT)
        .header("Content-Type", "application/json")
        .header("X-License-Key", license_key)
        .header("X-Install-Id", install_id)
        .body(body.to_string())
        .send();
    if let Err(error) = result {
        log_line(&format!("remote ack: {error}"));
    }
}

pub fn runtime_text(secs: u64) -> String {
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    }
}

/// Posts a screenshot or a short stats line to the webhook saved for this account.
pub fn deliver(
    configs: &std::path::Path,
    account: &str,
    kind: &str,
    script: &str,
    state: &str,
    runtime_sec: u64,
    hwnd: isize,
    simba: &std::path::Path,
    root: &std::path::Path,
    license_key: &str,
    install_id: &str,
) -> String {
    if kind == "screenshot" {
        let Some(png) = capture_png(simba, root, hwnd) else {
            return "Could not capture the client window.".into();
        };
        return upload_shot(license_key, install_id, &png);
    }
    let Some(url) = webhook_url(configs, account) else {
        return "Webhooks are off for this account, so nothing was posted.".into();
    };
    let client = match reqwest::blocking::Client::builder().timeout(Duration::from_secs(20)).build() {
        Ok(client) => client,
        Err(_) => return "Could not reach Discord.".into(),
    };
    let payload = json!({
        "username": "B.A.S.H. Bot",
        "content": format!("Stats Â· {script} on {account} Â· {state} Â· {}", runtime_text(runtime_sec)),
    });
    match client
        .post(&url)
        .header("Content-Type", "application/json")
        .body(payload.to_string())
        .send()
    {
        Ok(response) if response.status().is_success() => "Posted to Discord.".into(),
        Ok(_) => "Discord rejected the webhook.".into(),
        Err(_) => "Could not reach Discord.".into(),
    }
}

fn upload_shot(license_key: &str, install_id: &str, png: &[u8]) -> String {
    let client = match reqwest::blocking::Client::builder().timeout(Duration::from_secs(20)).build() {
        Ok(client) => client,
        Err(_) => return "Could not reach the account page.".into(),
    };
    match client
        .post(format!("{PREMIUM_API}/v1/remote/shot"))
        .header("User-Agent", USER_AGENT)
        .header("Content-Type", "image/png")
        .header("X-License-Key", license_key)
        .header("X-Install-Id", install_id)
        .body(png.to_vec())
        .send()
    {
        Ok(response) if response.status().is_success() => "Screenshot is on your account page.".into(),
        Ok(_) => "Could not save the screenshot.".into(),
        Err(_) => "Could not reach the account page.".into(),
    }
}

fn webhook_url(configs: &std::path::Path, account: &str) -> Option<String> {
    let text = std::fs::read_to_string(configs.join("BASettings.ini")).ok()?;
    let section = agility::ini_section(&text, &format!("{account} Webhook Settings"));
    if !agility::ini_bool(&section, "EnableWebhooks", false) {
        return None;
    }
    let url = agility::ini_get(&section, "WebhookURL")?;
    let discord = url.starts_with("https://discord.com/api/webhooks/")
        || url.starts_with("https://discordapp.com/api/webhooks/");
    if discord { Some(url) } else { None }
}

fn capture_png(simba: &std::path::Path, root: &std::path::Path, hwnd: isize) -> Option<Vec<u8>> {
    let dir = std::env::temp_dir();
    let stamp = std::process::id();
    let script_path = dir.join(format!("bash-client-shot-{stamp}.simba"));
    let png_path = dir.join(format!("bash-client-shot-{stamp}.png"));
    let _ = std::fs::remove_file(&png_path);
    let saved = png_path.display().to_string().replace('\\', "\\\\");
    let source = format!(
        "var\r\n  bmp: TMufasaBitmap;\r\nbegin\r\n  bmp.FromClient();\r\n  bmp.SaveToFile('{saved}');\r\n  bmp.Free();\r\nend.\r\n"
    );
    if std::fs::write(&script_path, source).is_err() {
        return None;
    }
    let mut command = std::process::Command::new(simba);
    command
        .current_dir(root)
        .arg(format!("--target={}", hwnd as i32))
        .arg("--run")
        .arg(&script_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            log_line(&format!("remote shot: {error}"));
            let _ = std::fs::remove_file(&script_path);
            return None;
        }
    };
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > std::time::Duration::from_secs(20) => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(_) => break,
        }
    }
    let bytes = std::fs::read(&png_path).ok().filter(|data| data.len() > 100);
    let _ = std::fs::remove_file(&script_path);
    let _ = std::fs::remove_file(&png_path);
    if bytes.is_none() {
        log_line("remote shot: Simba did not write a client image");
    }
    bytes
}