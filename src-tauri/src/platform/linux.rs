use super::{Features, SystemStats, PAGE_TEXT_SCRIPT};
use crate::config::AppConfig;
use gtk::glib::object::ObjectType;
use gtk::glib::{markup_escape_text, Variant};
use gtk::prelude::{GtkSettingsExt, WidgetExt, WidgetExtManual};
use gtk::{gio, glib};
use pokeidle_core::process::{kb_field, linux_data_root, ppid_from_stat, tree_of};
use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::CStr;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;
use tauri::{Webview, Window};
use webkit2gtk::WebViewExt;

/// O WebKitGTK não tem um modo de baixa memória que ligue e desligue por tela.
pub const FEATURES: Features = Features {
    eco_mode: false,
    reduce_animations_on_restart: false,
};

/// Precisa rodar antes de qualquer janela: os processos do motor web herdam a variável.
pub fn init(_config: &AppConfig) {
    const VAR: &str = "GST_PLUGIN_FEATURE_RANK";
    let ranks = std::env::var(VAR).into_iter().chain([alpha_decoders_off()]);
    std::env::set_var(VAR, ranks.collect::<Vec<_>>().join(","));
}

/// Os vídeos da página inicial do pokeidle.io são VP9 com transparência, e o decodificador
/// desse formato no GStreamer (visto no 1.26.2 com placa AMD) derruba a página inteira.
/// Sem ele, o vídeo toca pelo decodificador comum, só que sem transparência.
fn alpha_decoders_off() -> String {
    let gpus: Vec<String> = fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.starts_with("renderD"))
        .collect();
    let mut off = Vec::new();
    for codec in ["vp8", "vp9"] {
        for prefix in ["", "va", "nv", "v4l2sl"] {
            off.push(format!("{prefix}{codec}alphadecodebin:NONE"));
        }
        // Com mais de uma placa de vídeo, o nome inclui qual delas é usada.
        off.extend(gpus.iter().map(|gpu| format!("va{codec}{gpu}alphadecodebin:NONE")));
    }
    off.join(",")
}

pub fn data_root() -> PathBuf {
    let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    linux_data_root(xdg, std::env::home_dir()).unwrap_or_else(|| std::env::temp_dir().join("pokeidle-multideck"))
}

/// Liga o `prefers-reduced-motion` das páginas, que o CSS do pokeidle.io respeita.
/// As animações decorativas do jogo derrubam o WebKitGTK para a metade dos quadros por
/// segundo do Chrome. Vale na hora e para o app todo. Só pode rodar na thread da janela.
pub fn set_reduce_animations(reduce: bool) {
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_enable_animations(!reduce);
    }
}

/// O WebKit deixa os timers de páginas escondidas mais lentos, e a conta renderia menos
/// em segundo plano. Desliga isso só nesta tela.
pub fn keep_running_when_hidden(wv: &Webview) {
    let _ = wv.with_webview(|pw| {
        let Some(settings) = WebViewExt::settings(&pw.inner()) else {
            return;
        };
        // SAFETY: roda na thread do GTK; a lista é liberada no fim e os itens só são usados antes disso.
        unsafe {
            let list = webkit2gtk_sys::webkit_settings_get_all_features();
            for i in 0..webkit2gtk_sys::webkit_feature_list_get_length(list) {
                let feature = webkit2gtk_sys::webkit_feature_list_get(list, i);
                let id = CStr::from_ptr(webkit2gtk_sys::webkit_feature_get_identifier(feature));
                if id.to_bytes().starts_with(b"HiddenPageDOMTimerThrottling") {
                    webkit2gtk_sys::webkit_settings_set_feature_enabled(settings.as_ptr(), feature, glib::ffi::GFALSE);
                }
            }
            webkit2gtk_sys::webkit_feature_list_unref(list);
        }
    });
}

/// Quem descobre isso no Linux é `watch_window_shown`.
pub fn is_minimized(_win: &Window) -> bool {
    false
}

/// Avisa quando a janela deixa de aparecer (minimizada, por exemplo) e quando volta.
/// Sem isso o WebKit segue desenhando à toa. A pista é que o sistema para de pedir quadros à
/// janela: um quadro pedido aqui fica sem resposta até ela reaparecer.
/// Testado no X11. O KDE no Wayland (KWin 6.3) continua pedindo quadros à janela minimizada,
/// então nele só a bandeja põe as contas em stand-by. Só pode rodar na thread da janela.
pub fn watch_window_shown(win: &Window, on_change: impl Fn(bool) + 'static) {
    const CHECK_EVERY: Duration = Duration::from_secs(2);
    // Duas checagens seguidas sem resposta, para um engasgo do app não contar como minimizado.
    const MISSES_TO_HIDE: u32 = 2;

    let Ok(window) = win.gtk_window() else {
        return;
    };
    let on_change = Rc::new(on_change);
    let waiting = Rc::new(Cell::new(false));
    let misses = Rc::new(Cell::new(0));
    glib::timeout_add_local(CHECK_EVERY, move || {
        if !window.is_visible() {
            // Na bandeja: já é tratado por quem escondeu a janela.
            misses.set(0);
        } else if waiting.get() {
            misses.set(misses.get() + 1);
            if misses.get() == MISSES_TO_HIDE {
                on_change(false);
            }
        } else {
            waiting.set(true);
            let (on_change, waiting, misses) = (on_change.clone(), waiting.clone(), misses.clone());
            window.add_tick_callback(move |_, _| {
                waiting.set(false);
                if misses.replace(0) >= MISSES_TO_HIDE {
                    on_change(true);
                }
                glib::ControlFlow::Break
            });
        }
        glib::ControlFlow::Continue
    });
}

pub fn set_mute(wv: &Webview, muted: bool) {
    let _ = wv.with_webview(move |pw| pw.inner().set_is_muted(muted));
}

/// Sem equivalente por tela. Limpar o cache do WebKit foi medido e não libera nada; quando a
/// memória do PC aperta, o Linux já tira da RAM o que as contas em stand-by não usam.
pub fn set_low_memory(_wv: &Webview, _low: bool) {}

/// Entrega o JSON de `PAGE_TEXT_SCRIPT`. Se a página travou, `done` nunca é chamado.
pub fn read_page_text(wv: &Webview, done: impl FnOnce(String) + Send + 'static) {
    let _ = wv.with_webview(move |pw| {
        pw.inner()
            .evaluate_javascript(PAGE_TEXT_SCRIPT, None, None, gio::Cancellable::NONE, move |result| {
                if let Ok(value) = result {
                    done(value.to_string());
                }
            });
    });
}

fn send_notification(title: &str, body: &str) -> Result<(), glib::Error> {
    let args = glib::Variant::from((
        "PokeIdle MultiDeck",
        0u32,
        "",
        title,
        // O corpo aceita marcação HTML, e o texto pode trazer nomes vindos do jogo.
        markup_escape_text(body).as_str(),
        Vec::<String>::new(),
        HashMap::<String, Variant>::new(),
        -1i32,
    ));
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?.call_sync(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Notify",
        Some(&args),
        None,
        gio::DBusCallFlags::NONE,
        5000,
        gio::Cancellable::NONE,
    )?;
    Ok(())
}

pub fn notify(title: &str, body: &str) {
    let (title, body) = (title.to_string(), body.to_string());
    std::thread::spawn(move || {
        if let Err(e) = send_notification(&title, &body) {
            eprintln!("Não foi possível mostrar a notificação: {e}");
        }
    });
}

fn parent_pids() -> HashMap<u32, u32> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return HashMap::new();
    };
    entries
        .flatten()
        .filter_map(|e| {
            let pid = e.file_name().to_str()?.parse().ok()?;
            let stat = fs::read_to_string(e.path().join("stat")).ok()?;
            Some((pid, ppid_from_stat(&stat)?))
        })
        .collect()
}

/// PSS divide a memória compartilhada entre quem a usa, então a soma não conta nada em dobro.
fn pss_kb(pid: u32) -> u64 {
    fs::read_to_string(format!("/proc/{pid}/smaps_rollup"))
        .ok()
        .and_then(|s| kb_field(&s, "Pss"))
        .unwrap_or(0)
}

pub fn read_system_stats() -> SystemStats {
    const GB_IN_KB: f64 = 1024.0 * 1024.0;
    let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let field = |name| kb_field(&meminfo, name).unwrap_or(0) as f64 / GB_IN_KB;
    let app_kb: u64 = tree_of(&parent_pids(), std::process::id()).into_iter().map(pss_kb).sum();
    SystemStats {
        ram_free_gb: field("MemAvailable"),
        ram_total_gb: field("MemTotal"),
        app_ram_mb: app_kb as f64 / 1024.0,
    }
}
