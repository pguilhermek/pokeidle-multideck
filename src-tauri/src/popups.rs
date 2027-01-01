//! Pop-ups e abas novas que as páginas pedem para abrir (votação, Tracker, chat, pagamento...).
//! Cada pedido vira uma janela do app com o login da conta que o fez, como no navegador.
//! Quem abre é sempre a página, depois de um clique da pessoa; o app não abre nada sozinho.
use crate::config::profile_dir;
use crate::{diary, platform, SharedState};
use pokeidle_core::diary::{Event, Kind};
use pokeidle_core::popup::{can_open, is_app_address, window_title};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::webview::{NewWindowFeatures, NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, LogicalPosition, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};

/// Um site com anúncios agressivos não pode encher a tela de janelas.
const MAX_PER_OWNER: usize = 10;
const SIZE: (f64, f64) = (1100.0, 760.0);
const MIN_SIZE: (f64, f64) = (320.0, 240.0);

static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

fn prefix(owner: &str) -> String {
    format!("popup-{owner}-")
}

fn owned_by(app: &AppHandle, owner: &str) -> Vec<WebviewWindow> {
    let prefix = prefix(owner);
    app.webview_windows().into_values().filter(|w| w.label().starts_with(&prefix)).collect()
}

/// O número, e não o apelido, que o modo privacidade esconde na interface.
fn account_name(owner: &str) -> String {
    owner.strip_prefix("slot-").map(|id| format!("Conta {id}")).unwrap_or_default()
}

/// Um pouco deslocada da janela principal, no mesmo monitor.
fn position(app: &AppHandle, already_open: usize) -> Option<LogicalPosition<f64>> {
    let main = app.get_window("main").filter(|w| !platform::is_minimized(w))?;
    let pos = main.outer_position().ok()?.to_logical::<f64>(main.scale_factor().ok()?);
    let offset = 60.0 + 30.0 * already_open as f64;
    Some(LogicalPosition::new(pos.x + offset, pos.y + offset))
}

fn refuse(owner: &str, why: &str, site: &str) -> NewWindowResponse<Wry> {
    let event = Event::new(Kind::Popup, "janela recusada").detail(format!("{why}: {site}"));
    diary::log(Event { account: owner.strip_prefix("slot-").and_then(|id| id.parse().ok()), ..event });
    NewWindowResponse::Deny
}

/// Resposta aos pedidos de janela nova das páginas de `owner` ("slot-1", "lives").
pub fn handler(
    app: AppHandle,
    owner: String,
) -> impl Fn(Url, NewWindowFeatures) -> NewWindowResponse<Wry> + Send + 'static {
    move |url, features| {
        let already_open = owned_by(&app, &owner).len();
        // Só o site: o resto do endereço pode trazer um código de login.
        let site = url.host_str().unwrap_or(url.scheme());
        if !can_open(url.scheme(), url.domain()) {
            return refuse(&owner, "endereço que não é da internet", site);
        }
        if already_open >= MAX_PER_OWNER {
            return refuse(&owner, "janelas demais", site);
        }
        // Criar uma janela enquanto outra ainda está sendo criada congela o app no Windows. Aqui não
        // dá para esperar a vez, então o pedido que chega nesse instante é recusado, como faz o
        // bloqueador de pop-ups de um navegador.
        let state = app.state::<Arc<SharedState>>();
        let Ok(_ops) = state.webview_ops.try_lock() else {
            return refuse(&owner, "outra janela estava abrindo", site);
        };
        match open_requested_window(&app, &owner, already_open, features) {
            Ok(window) => NewWindowResponse::Create { window },
            Err(e) => {
                diary::failure("abrir a janela", e);
                refuse(&owner, "erro ao abrir", site)
            }
        }
    }
}

/// Roda na thread da janela, porque o motor web espera a janela pronta como resposta. Não congela
/// o Windows como um comando síncrono: o wry só chama isto depois que o evento do WebView2 termina.
/// Nunca chame de um `#[tauri::command]`.
fn open_requested_window(
    app: &AppHandle,
    owner: &str,
    already_open: usize,
    features: NewWindowFeatures,
) -> tauri::Result<WebviewWindow> {
    let account = account_name(owner);
    let site = Arc::new(Mutex::new(String::new()));
    let (site_title, account_title) = (site.clone(), account.clone());
    let size = features.size().map_or(SIZE, |s| (s.width.max(MIN_SIZE.0), s.height.max(MIN_SIZE.1)));

    // Começa em branco: é o motor web que carrega o endereço, ligado à página que pediu.
    let blank = WebviewUrl::External(Url::parse("about:blank").expect("endereço fixo"));
    let label = format!("{}{}", prefix(owner), NEXT_ID.fetch_add(1, Ordering::Relaxed));
    let mut builder = WebviewWindowBuilder::new(app, label, blank)
        .title(window_title("", "PokeIdle MultiDeck", &account))
        .inner_size(size.0, size.1)
        .min_inner_size(MIN_SIZE.0, MIN_SIZE.1)
        .data_directory(profile_dir(owner))
        .zoom_hotkeys_enabled(true)
        .on_navigation(|url| !is_app_address(url.scheme(), url.domain()))
        .on_new_window(handler(app.clone(), owner.to_string()))
        .on_page_load(move |window, page| {
            if page.event() == PageLoadEvent::Started {
                let host = page.url().host_str().unwrap_or_default().to_string();
                if !host.is_empty() {
                    let _ = window.set_title(&window_title(&host, "", &account));
                }
                *site.lock().unwrap() = host;
            }
        })
        .on_document_title_changed(move |window, title| {
            let _ = window.set_title(&window_title(&site_title.lock().unwrap(), &title, &account_title));
        });
    if let Some(pos) = position(app, already_open) {
        builder = builder.position(pos.x, pos.y);
    }
    let window = platform::link_to_opener(builder, &features).build()?;
    platform::follow_page(&window);
    Ok(window)
}

/// Fecha as janelas que são um pedaço da própria página do jogo, como o chat solto: sem a conta
/// aberta, elas ficariam mortas na tela. As que têm site próprio, como um pagamento, continuam.
pub fn close_orphans(app: &AppHandle, owner: &str) {
    for window in owned_by(app, owner) {
        if window.url().is_ok_and(|url| url.scheme() == "about") {
            let _ = window.close();
        }
    }
}
