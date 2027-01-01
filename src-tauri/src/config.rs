use pokeidle_core::hunts::History;
use pokeidle_core::logfile::LogFiles;
use pokeidle_core::vote::VoteRecord;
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
    /// Pede às páginas para reduzir animações decorativas.
    pub reduce_animations: bool,
    pub start_muted: bool,
    /// Ao abrir o app, religa as contas que estavam ligadas.
    pub reopen_accounts: bool,
    pub poll_seconds: u64,
    pub alert_conflict: bool,
    pub alert_disconnect: bool,
    /// Avisa quando outra hunt já medida rende mais que a atual.
    pub alert_better_hunt: bool,
    /// Lembra quando o voto do "Vote & Ganhe" libera.
    pub alert_vote: bool,
    /// Avisa quando o Pokemon ou o time todo cai.
    pub alert_faint: bool,
    /// Mostra cada captura em uma notificação do sistema.
    pub notify_captures: bool,
    pub auto_reload_stuck: bool,
    pub desktop_notifications: bool,
    pub idle_alert_minutes: u64,
    pub alert_potions: bool,
    pub alert_pokeballs: bool,
    pub alert_revives: bool,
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
            reopen_accounts: true,
            poll_seconds: 10,
            alert_conflict: true,
            alert_disconnect: true,
            alert_better_hunt: true,
            alert_vote: true,
            alert_faint: true,
            notify_captures: true,
            auto_reload_stuck: true,
            desktop_notifications: true,
            idle_alert_minutes: 5,
            alert_potions: false,
            alert_pokeballs: false,
            alert_revives: false,
            min_potions: 5,
            min_pokeballs: 10,
            min_revives: 5,
            discord_webhook_url: String::new(),
            nicknames: vec![String::new(); 4],
        }
    }
}

/// Como o app estava, para voltar igual depois de fechar ou atualizar. Fica fora do
/// `config.json` porque muda o tempo todo, e um erro aqui não pode custar as configurações.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub layout: String,
    pub focused_slot: u8,
    pub accounts: [SessionAccount; 4],
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionAccount {
    pub open: bool,
    /// O quadro de XP estava na tela, ou seja, havia uma hunt em andamento.
    pub hunting: bool,
    pub muted: bool,
    pub zoom: f64,
}

impl Default for SessionAccount {
    fn default() -> Self {
        Self { open: false, hunting: false, muted: false, zoom: 1.0 }
    }
}

impl Default for Session {
    fn default() -> Self {
        Self { layout: "1x1".into(), focused_slot: 1, accounts: Default::default() }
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

/// As contas dividem um perfil, e é isso que as deixa usar o mesmo processo do motor web. Quem separa
/// os logins é o próprio jogo, pelo número da conta no endereço (veja `account_url`).
const ACCOUNTS_PROFILE: &str = "contas";

pub fn profile_dir(name: &str) -> PathBuf {
    let name = if name.starts_with("slot-") { ACCOUNTS_PROFILE } else { name };
    let dir = app_data_root().join("profiles").join(name);
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Até a 0.1.4 cada conta tinha um perfil só dela, e os logins de lá não valem no perfil dividido.
/// Os perfis antigos ficam no disco: voltar para uma versão anterior encontra os logins como estavam.
pub fn needs_new_logins() -> bool {
    let profiles = app_data_root().join("profiles");
    !profiles.join(ACCOUNTS_PROFILE).exists() && (1..=4).any(|id| profiles.join(format!("slot-{id}")).exists())
}

fn config_path() -> PathBuf {
    app_data_root().join("config.json")
}

fn session_path() -> PathBuf {
    app_data_root().join("session.json")
}

pub fn load_session() -> Session {
    fs::read_to_string(session_path())
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_session(session: &Session) -> Result<(), String> {
    write_whole(&session_path(), session)
}

/// Grava em outro arquivo e troca, para uma queda de energia não deixar o arquivo pela metade.
fn write_whole(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let temp = path.with_extension("tmp");
    let json = serde_json::to_string(value).map_err(|e| e.to_string())?;
    fs::write(&temp, json).and_then(|_| fs::rename(&temp, path)).map_err(|e| e.to_string())
}

fn hunts_path() -> PathBuf {
    app_data_root().join("hunts.json")
}

pub fn load_hunts() -> History {
    let Ok(raw) = fs::read_to_string(hunts_path()) else {
        return History::default();
    };
    serde_json::from_str(&raw).unwrap_or_else(|e| {
        crate::diary::failure("ler as medidas do HxH", format!("{:?}, linha {} coluna {}", e.classify(), e.line(), e.column()));
        // Começa outro sem apagar o que não conseguiu ler.
        let _ = fs::rename(hunts_path(), hunts_path().with_extension("ilegivel"));
        History::default()
    })
}

pub fn save_hunts(history: &History) -> Result<(), String> {
    write_whole(&hunts_path(), history)
}

/// O registro do HxH. Com 4 contas caçando o dia inteiro, cada arquivo guarda perto de duas semanas.
pub fn hxh_log() -> LogFiles {
    LogFiles::new(&app_data_root(), "registro-hxh", 8 * 1024 * 1024)
}

/// O registro do aplicativo.
pub fn app_log() -> LogFiles {
    LogFiles::new(&app_data_root(), "registro-app", 2 * 1024 * 1024)
}

fn votes_path() -> PathBuf {
    app_data_root().join("votes.json")
}

pub fn load_votes() -> [VoteRecord; 4] {
    fs::read_to_string(votes_path())
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_votes(votes: &[VoteRecord; 4]) -> Result<(), String> {
    write_whole(&votes_path(), votes)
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
        crate::diary::failure("ler as configurações", "o arquivo não tem o formato esperado; voltou ao padrão");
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
