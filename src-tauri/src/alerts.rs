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
        // O endereço do webhook é secreto e não pode aparecer em uma mensagem de erro.
        .map_err(|e| e.without_url().to_string())?;

    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status()));
    }
    Ok(())
}
