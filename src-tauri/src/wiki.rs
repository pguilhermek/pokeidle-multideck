//! Wiki do jogo em um painel ao lado das contas.
//!
//! O jogo só abre a Wiki depois do login, mas os textos dela ficam em um arquivo público do site. Esta
//! tela abre um endereço leve do pokeidle.io, sem conta nenhuma, e `wiki.js` monta a Wiki ali com esse
//! arquivo. Nada é copiado para o app, então ela acompanha as atualizações do jogo.
use crate::config::profile_dir;
use crate::{diary, apply_layout_internal, platform, SharedState, BOT_BAR_H, GAP, TOP_BAR_H};
use pokeidle_core::forecast::{type_chart, POTENCY};
use std::sync::Arc;
use tauri::webview::WebviewBuilder;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, State, Url, WebviewUrl};

const LABEL: &str = "wiki";
/// Página curta e sem scripts. `wiki.js` só age neste endereço.
const HOME: &str = "https://pokeidle.io/robots.txt";
pub const DRAWER_W: f64 = 460.0;
const HEADER_H: f64 = 40.0;

/// Posiciona ou esconde a Wiki junto com o resto da janela.
pub fn place(app: &AppHandle, win_w: f64, win_h: f64, visible: bool) {
    let Some(wv) = app.get_webview(LABEL) else {
        return;
    };
    if !visible {
        let _ = wv.hide();
        return;
    }
    let y = TOP_BAR_H + HEADER_H;
    let _ = wv.set_position(LogicalPosition::new(win_w - DRAWER_W + 1.0, y));
    let _ = wv.set_size(LogicalSize::new(DRAWER_W - GAP, (win_h - y - BOT_BAR_H).max(80.0)));
    let _ = wv.show();
}

fn script() -> Result<String, String> {
    let types = serde_json::to_string(&type_chart()).map_err(|e| e.to_string())?;
    Ok(format!("{{ const TIPOS = {types}, POTENCIAS = {POTENCY:?};\n{} }}", include_str!("wiki.js")))
}

/// Abre a Wiki se o painel dela está na tela e fecha se não está, o que devolve a memória.
/// Precisa ser `async` pelo mesmo motivo de `start_slot`.
#[tauri::command]
pub async fn sync_wiki(app: AppHandle, state: State<'_, Arc<SharedState>>) -> Result<(), String> {
    let _ops = state.webview_ops.lock().unwrap();
    let wanted = state.layout.lock().unwrap().drawer == LABEL;
    match app.get_webview(LABEL) {
        Some(wv) if !wanted => return wv.close().map_err(|e| e.to_string()),
        None if wanted => {}
        _ => return Ok(()),
    }
    let win = app.get_window("main").ok_or("Janela principal não encontrada")?;
    let home = Url::parse(HOME).map_err(|e| e.to_string())?;
    win.add_child(
        // O mesmo perfil da interface: não é o de nenhuma conta e evita abrir mais um navegador inteiro.
        WebviewBuilder::new(LABEL, WebviewUrl::External(home))
            .data_directory(profile_dir("shell"))
            .additional_browser_args(platform::browser_args())
            .zoom_hotkeys_enabled(true)
            .initialization_script(script()?)
            // A Wiki não alcança os comandos do app; é pelo título que ela diz que falhou.
            .on_document_title_changed(|_, title| {
                if let Some(why) = title.strip_prefix("Wiki não abriu: ") {
                    diary::failure("abrir a Wiki", why);
                }
            })
            .on_navigation(|url| url.scheme() == "https" && url.host_str() == Some("pokeidle.io")),
        LogicalPosition::new(800.0, TOP_BAR_H + HEADER_H),
        LogicalSize::new(DRAWER_W, 500.0),
    )
    .map_err(|e| e.to_string())?;

    let layout = state.layout.lock().unwrap().clone();
    apply_layout_internal(&app, &layout);
    Ok(())
}

/// Volta para a lista de capítulos, também quando a pessoa seguiu um link ou a internet caiu.
#[tauri::command]
pub fn reload_wiki(app: AppHandle) -> Result<(), String> {
    let Some(wv) = app.get_webview(LABEL) else {
        return Ok(());
    };
    wv.navigate(Url::parse(HOME).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
