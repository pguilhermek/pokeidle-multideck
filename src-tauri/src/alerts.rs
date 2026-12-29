use chrono::Local;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct AlertEvent {
    pub slot_id: u8,
    pub level: String, // "ok" | "warn" | "err"
    pub message: String,
    pub time: String,
}

impl AlertEvent {
    pub fn now(slot_id: u8, level: &str, message: impl Into<String>) -> Self {
        Self {
            slot_id,
            level: level.to_string(),
            message: message.into(),
            time: Local::now().format("%H:%M:%S").to_string(),
        }
    }
}

pub async fn send_discord_webhook(url: &str, title: &str, description: &str, color: u32) -> Result<(), String> {
    if url.trim().is_empty() {
        return Ok(());
    }
    let payload = serde_json::json!({
        "username": "PokeIdle MultiDeck",
        "embeds": [{
            "title": title,
            "description": description,
            "color": color,
            "footer": {
                "text": format!("PokeIdle MultiDeck · {}", Local::now().format("%d/%m %H:%M:%S"))
            }
        }]
    });

    let client = reqwest::Client::new();
    let res = client
        .post(url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status()));
    }
    Ok(())
}

#[cfg(windows)]
pub fn show_windows_toast(title: &str, body: &str) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let safe_title = title.replace('\'', "''").replace('"', "");
    let safe_body = body.replace('\'', "''").replace('"', "");

    let script = format!(
        "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; \
         $xml = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); \
         $nodes = $xml.GetElementsByTagName('text'); \
         $nodes.Item(0).AppendChild($xml.CreateTextNode('{safe_title}')) > $null; \
         $nodes.Item(1).AppendChild($xml.CreateTextNode('{safe_body}')) > $null; \
         $toast = [Windows.UI.Notifications.ToastNotification]::new($xml); \
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('PokeIdle MultiDeck').Show($toast)"
    );

    std::thread::spawn(move || {
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    });
}

#[cfg(not(windows))]
pub fn show_windows_toast(_title: &str, _body: &str) {}
