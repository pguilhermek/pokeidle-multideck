//! Procura, baixa e instala versões novas. Nada aqui fecha o app sem a pessoa pedir: o download
//! acontece com as contas rodando, e a instalação espera "Atualizar agora" ou o fechamento do app.
use crate::platform::{self, InstallOutcome};
use crate::{diary, SharedState};
use pokeidle_core::diary::{Event, Kind};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

const FIRST_CHECK: Duration = Duration::from_secs(5);
const CHECK_EVERY: Duration = Duration::from_secs(4 * 60 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Checking,
    UpToDate,
    Downloading,
    Ready,
    Installing,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateStatus {
    pub phase: Phase,
    pub current: String,
    /// Versão nova, já baixada ou sendo baixada.
    pub version: Option<String>,
    pub notes: Option<String>,
    pub error: Option<String>,
    pub install_on_close: bool,
}

struct Package {
    update: Update,
    bytes: Vec<u8>,
}

pub struct Updates {
    status: Mutex<UpdateStatus>,
    package: Mutex<Option<Arc<Package>>>,
}

impl Updates {
    pub fn new(current: String) -> Self {
        Self {
            status: Mutex::new(UpdateStatus {
                phase: Phase::Idle,
                current,
                version: None,
                notes: None,
                error: None,
                install_on_close: false,
            }),
            package: Mutex::new(None),
        }
    }
}

fn change(app: &AppHandle, edit: impl FnOnce(&mut UpdateStatus)) -> UpdateStatus {
    let updates = app.state::<Updates>();
    let status = {
        let mut guard = updates.status.lock().unwrap();
        edit(&mut guard);
        guard.clone()
    };
    let _ = app.emit_to("shell", "update-status", &status);
    status
}

/// Verifica e já marca como ocupado, para duas buscas não correrem juntas.
fn begin(app: &AppHandle) -> bool {
    let mut free = false;
    change(app, |s| {
        free = !matches!(s.phase, Phase::Checking | Phase::Downloading | Phase::Installing);
        if free {
            s.phase = Phase::Checking;
            s.error = None;
        }
    });
    free
}

/// Devolve `false` quando não há nada mais novo do que o já instalado ou baixado.
async fn fetch(app: &AppHandle) -> Result<bool, tauri_plugin_updater::Error> {
    let updater = app.updater_builder().timeout(CHECK_TIMEOUT).build()?;
    let Some(mut update) = updater.check().await? else {
        return Ok(false);
    };
    let downloaded = app.state::<Updates>().package.lock().unwrap().as_ref().map(|p| p.update.version.clone());
    if downloaded.as_ref() == Some(&update.version) {
        return Ok(false);
    }
    change(app, |s| {
        s.phase = Phase::Downloading;
        s.version = Some(update.version.clone());
        s.notes = update.body.clone();
    });
    update.timeout = Some(DOWNLOAD_TIMEOUT);
    // `download` também confere a assinatura.
    let bytes = update.download(|_, _| {}, || {}).await?;
    *app.state::<Updates>().package.lock().unwrap() = Some(Arc::new(Package { update, bytes }));
    Ok(true)
}

async fn check(app: AppHandle, manual: bool) -> UpdateStatus {
    if !platform::can_update() {
        return change(&app, |s| {
            s.error = manual.then(|| "Esta cópia não veio de um instalador, então não se atualiza sozinha.".into());
        });
    }
    if !begin(&app) {
        return change(&app, |_| {});
    }
    let result = fetch(&app).await;
    let package = app.state::<Updates>().package.lock().unwrap().clone();
    let status = change(&app, |s| {
        s.version = package.as_ref().map(|p| p.update.version.clone());
        s.notes = package.as_ref().and_then(|p| p.update.body.clone());
        s.phase = match (&package, &result) {
            (Some(_), _) => Phase::Ready,
            (None, Ok(_)) => Phase::UpToDate,
            (None, Err(_)) => Phase::Idle,
        };
        if let Err(e) = &result {
            diary::failure("buscar atualização", e);
            // Sem internet na busca automática não é motivo para incomodar; ela tenta de novo depois.
            s.error = manual.then(|| "Não foi possível buscar atualizações. Confira a internet e tente de novo.".into());
        }
    });
    if let (Ok(true), Some(version)) = (&result, &status.version) {
        diary::log(Event::new(Kind::Update, "atualização baixada").detail(version));
        if app.state::<Arc<SharedState>>().config.lock().unwrap().desktop_notifications {
            platform::notify(
                "Atualização pronta",
                &format!("A versão {version} já foi baixada. Abra o app para escolher quando instalar."),
                false,
            );
        }
    }
    status
}

pub fn start_background_checks(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        loop {
            tauri::async_runtime::block_on(check(app.clone(), false));
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

/// Instala o que já foi baixado. No Linux o pedido de senha aparece com as contas ainda rodando;
/// no Windows o instalador precisa do app fechado e o abre de novo quando `reopen` é verdadeiro.
fn install(app: &AppHandle, reopen: bool) -> Result<(), String> {
    let Some(package) = app.state::<Updates>().package.lock().unwrap().clone() else {
        return Err("Nenhuma atualização baixada.".into());
    };
    // No Windows, o instalador encerra o app sem voltar aqui.
    diary::log(Event::new(Kind::Update, "instalando a atualização").detail(&package.update.version));
    crate::flush_log(app);
    match platform::install_update(app, &package.update, &package.bytes, reopen) {
        InstallOutcome::Installed => Ok(()),
        InstallOutcome::Failed(reason) => Err(reason),
    }
}

#[tauri::command]
pub fn update_status(updates: State<'_, Updates>) -> UpdateStatus {
    updates.status.lock().unwrap().clone()
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> UpdateStatus {
    check(app, true).await
}

#[tauri::command]
pub fn install_update_on_close(app: AppHandle, enabled: bool) -> UpdateStatus {
    change(&app, |s| s.install_on_close = enabled)
}

#[tauri::command]
pub async fn install_update_now(app: AppHandle) -> Result<(), String> {
    let mut ready = false;
    change(&app, |s| {
        ready = s.phase == Phase::Ready;
        if ready {
            s.phase = Phase::Installing;
            s.error = None;
        }
    });
    if !ready {
        return Err("A atualização ainda não está pronta.".into());
    }
    let handle = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || install(&handle, true))
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
    match result {
        Ok(()) => {
            diary::log(Event::new(Kind::App, "fechou").detail("para trocar de versão"));
            crate::flush_log(&app);
            app.restart()
        }
        Err(reason) => {
            change(&app, |s| {
                s.phase = Phase::Ready;
                s.error = Some(reason.clone());
            });
            Err(reason)
        }
    }
}

/// Todo fechamento de verdade passa por aqui, para respeitar "Instalar quando eu fechar".
pub fn quit(app: &AppHandle) {
    let mut install_first = false;
    let mut installing = false;
    change(app, |s| {
        installing = s.phase == Phase::Installing;
        install_first = s.phase == Phase::Ready && s.install_on_close;
        if install_first {
            s.phase = Phase::Installing;
        }
    });
    // Fechar no meio da instalação a deixaria pela metade.
    if installing {
        return;
    }
    diary::log(Event::new(Kind::App, "fechou"));
    crate::flush_log(app);
    if !install_first {
        app.exit(0);
        return;
    }
    if let Some(win) = app.get_window("main") {
        let _ = win.hide();
    }
    let app = app.clone();
    std::thread::spawn(move || {
        // Se a pessoa cancelar a senha, o app só fecha, e a próxima abertura oferece de novo.
        if let Err(e) = install(&app, false) {
            diary::failure("instalar a atualização ao fechar", e);
        }
        app.exit(0);
    });
}
