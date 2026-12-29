use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

// `default`: um config.json de versão anterior, sem as opções novas, continua valendo.
// Sem isso ele seria descartado, e os apelidos e o webhook se perderiam.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub minimize_to_tray: bool,
    pub low_memory_default: bool,
    /// Pede às páginas para reduzir animações decorativas. Só tem efeito no Linux.
    pub reduce_animations: bool,
    pub start_muted: bool,
    pub poll_seconds: u64,
    pub alert_conflict: bool,
    pub alert_disconnect: bool,
    pub auto_reload_stuck: bool,
    pub desktop_notifications: bool,
    pub idle_alert_minutes: u64,
    pub min_potions: u32,
    pub min_pokeballs: u32,
    pub min_revives: u32,
    pub discord_webhook_url: String,
    pub nicknames: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            minimize_to_tray: true,
            low_memory_default: true,
            reduce_animations: true,
            start_muted: false,
            poll_seconds: 10,
            alert_conflict: true,
            alert_disconnect: true,
            auto_reload_stuck: true,
            desktop_notifications: true,
            idle_alert_minutes: 5,
            min_potions: 5,
            min_pokeballs: 10,
            min_revives: 5,
            discord_webhook_url: String::new(),
            nicknames: vec![String::new(); 4],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutRequest {
    pub layout: String,
    pub focused_slot: u8,
    pub visible_slots: Vec<u8>,
    pub drawer: String,
    pub overlay_open: bool,
    pub lives_loaded: bool,
}

impl Default for LayoutRequest {
    fn default() -> Self {
        Self {
            layout: "1x1".to_string(),
            focused_slot: 1,
            visible_slots: vec![1],
            drawer: "none".to_string(),
            overlay_open: false,
            lives_loaded: false,
        }
    }
}

pub fn app_data_root() -> PathBuf {
    let dir = crate::platform::data_root();
    let _ = create_private_dir(&dir);
    dir
}

/// A pasta guarda os logins e o webhook do Discord: no Linux, só o dono pode abrir.
/// No Windows, `%APPDATA%` já é restrito ao usuário.
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

pub fn profile_dir(name: &str) -> PathBuf {
    let dir = app_data_root().join("profiles").join(name);
    let _ = fs::create_dir_all(&dir);
    dir
}

fn config_path() -> PathBuf {
    app_data_root().join("config.json")
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&raw) {
            while cfg.nicknames.len() < 4 {
                cfg.nicknames.push(String::new());
            }
            return cfg;
        }
    }
    let def = AppConfig::default();
    let _ = save_config(&def);
    def
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let path = config_path();
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}
