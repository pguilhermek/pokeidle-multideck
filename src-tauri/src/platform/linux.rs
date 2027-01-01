use super::{Features, InstallOutcome, SystemStats, PAGE_TEXT_SCRIPT};
use crate::config::AppConfig;
use gtk::glib::object::ObjectType;
use gtk::glib::{markup_escape_text, Variant};
use gtk::prelude::{GtkSettingsExt, WidgetExt};
use gtk::{gio, glib};
use crate::diary;
use pokeidle_core::process::{cpu_secs_from_stat, kb_field, linux_data_root, ppid_from_stat, tree_of};
use std::collections::HashMap;
use std::ffi::CStr;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use tauri::utils::{config::BundleType, platform::bundle_type};
use tauri::webview::{NewWindowFeatures, WebviewBuilder};
use tauri::{AppHandle, LogicalSize, Webview, WebviewWindow, WebviewWindowBuilder, Window, Wry};
use tauri_plugin_updater::Update;
use webkit2gtk::{WebProcessTerminationReason, WebViewExt, WindowPropertiesExt};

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

/// O WebKitGTK não tem opções de abertura; o equivalente é feito em `keep_running_when_hidden`.
pub fn browser_args() -> &'static str {
    ""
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

/// No WebKitGTK 2.50 (Ubuntu 22.04), esconder e mostrar telas do mesmo processo o derruba em segundos,
/// com todas as contas dentro. No 2.52 o mesmo teste não derrubou nada.
fn sharing_is_stable() -> bool {
    // SAFETY: só leem a versão da biblioteca carregada.
    let version = unsafe { (webkit2gtk_sys::webkit_get_major_version(), webkit2gtk_sys::webkit_get_minor_version()) };
    version >= (2, 52)
}

/// Abre a conta no mesmo processo do motor web que outra já aberta: o código e as imagens do jogo
/// ficam na memória uma vez só. Chamar fora da thread da janela, porque espera por ela.
pub fn share_process(builder: WebviewBuilder<Wry>, open: Option<Webview>) -> WebviewBuilder<Wry> {
    struct Sendable(webkit2gtk::WebView);
    // SAFETY: só passa de uma thread para outra; quem usa a tela é a thread da janela, em `add_child`.
    unsafe impl Send for Sendable {}

    let Some(open) = open.filter(|_| sharing_is_stable()) else {
        return builder;
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = open.with_webview(move |pw| drop(tx.send(Sendable(pw.inner()))));
    match rx.recv() {
        Ok(Sendable(view)) => builder.with_related_view(view),
        Err(_) => builder,
    }
}

/// O WebKitGTK já avisa o processo novo que a tela está escondida.
pub fn stay_hidden(_wv: &Webview) {}

/// Depois disto cada conta recarregada ganha um processo próprio; elas voltam a dividir um só quando o
/// app reabre.
pub fn end_page_process(wv: &Webview) {
    let _ = wv.with_webview(|pw| pw.inner().terminate_web_process());
}

/// Avisa quando o processo da página acaba, e por quê.
pub fn on_page_process_end(wv: &Webview, ended: impl Fn(String) + Send + 'static) {
    let _ = wv.with_webview(move |pw| {
        pw.inner().connect_web_process_terminated(move |_, reason| {
            ended(match reason {
                WebProcessTerminationReason::Crashed => "quebrou".into(),
                WebProcessTerminationReason::ExceededMemoryLimit => "passou do limite de memória".into(),
                WebProcessTerminationReason::TerminatedByApi => "encerrado pelo app".into(),
                other => format!("{other:?}"),
            });
        });
    });
}

/// Liga a janela nova à página que a pediu: mesmo login, e as duas conseguem conversar.
pub fn link_to_opener<'a>(
    builder: WebviewWindowBuilder<'a, Wry, AppHandle>,
    features: &NewWindowFeatures,
) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    builder.with_related_view(features.opener().webview.clone())
}

/// Faz a janela seguir o que a página pede: o tamanho, que aqui só chega depois de aberta, e
/// fechar quando a página se fecha. Sem isso, sobraria uma janela vazia.
pub fn follow_page(window: &WebviewWindow) {
    let (sized, closed) = (window.clone(), window.clone());
    let _ = window.with_webview(move |pw| {
        let view = pw.inner();
        view.connect_ready_to_show(move |view| {
            let Some(area) = view.window_properties().map(|p| p.geometry()) else {
                return;
            };
            if area.width() > 0 && area.height() > 0 {
                let _ = sized.set_size(LogicalSize::new(area.width(), area.height()));
            }
        });
        view.connect_destroy(move |_| {
            let _ = closed.close();
        });
    });
}

/// No X11 o próprio WebKit para de desenhar com a janela minimizada. O KDE no Wayland não informa
/// isso a ninguém, então nele só a bandeja põe as contas em stand-by.
pub fn is_minimized(_win: &Window) -> bool {
    false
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
                match result {
                    Ok(value) => done(value.to_string()),
                    Err(e) => diary::failure("ler a página", e),
                }
            });
    });
}

fn send_notification(title: &str, body: &str, passing: bool) -> Result<(), glib::Error> {
    let mut hints = HashMap::<String, Variant>::new();
    if passing {
        hints.insert("transient".into(), true.into());
        hints.insert("suppress-sound".into(), true.into());
    }
    let args = glib::Variant::from((
        "PokeIdle MultiDeck",
        0u32,
        "",
        title,
        // O corpo aceita marcação HTML, e o texto pode trazer nomes vindos do jogo.
        markup_escape_text(body).as_str(),
        Vec::<String>::new(),
        hints,
        if passing { 6000i32 } else { -1 },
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

/// `passing`: some sozinha, sem som e sem ficar guardada na central de notificações.
pub fn notify(title: &str, body: &str, passing: bool) {
    let (title, body) = (title.to_string(), body.to_string());
    std::thread::spawn(move || {
        if let Err(e) = send_notification(&title, &body, passing) {
            diary::failure("mostrar a notificação", e);
        }
    });
}

/// Só os pacotes sabem se atualizar; uma cópia feita com `cargo run` não.
pub fn can_update() -> bool {
    matches!(bundle_type(), Some(BundleType::Deb | BundleType::Rpm))
}

/// O gerenciador de pacotes troca o programa com ele aberto, então as contas seguem rodando
/// enquanto a pessoa digita a senha. O instalador do Tauri não é usado porque, ao cancelar a
/// senha, ele a pede de novo por outros caminhos.
pub fn install_update(_app: &AppHandle, _update: &Update, bytes: &[u8], _reopen: bool) -> InstallOutcome {
    let (tool, flag, name) = match bundle_type() {
        Some(BundleType::Rpm) => ("rpm", "-U", "atualizacao.rpm"),
        _ => ("dpkg", "-i", "atualizacao.deb"),
    };
    let file = crate::config::app_data_root().join(name);
    if let Err(e) = fs::write(&file, bytes) {
        return InstallOutcome::Failed(format!("Não foi possível salvar o pacote: {e}"));
    }
    let status = Command::new("pkexec").arg(tool).arg(flag).arg(&file).status();
    let _ = fs::remove_file(&file);
    match status {
        Ok(s) if s.success() => InstallOutcome::Installed,
        // 126: a janela da senha foi fechada. 127: sem autorização ou senha errada.
        Ok(s) if matches!(s.code(), Some(126 | 127)) => {
            InstallOutcome::Failed("A senha não foi confirmada. Nada mudou, e as contas continuam rodando.".into())
        }
        Ok(s) => InstallOutcome::Failed(format!("O sistema recusou o pacote ({tool}: {s}).")),
        Err(e) => InstallOutcome::Failed(format!("Não foi possível pedir a senha do sistema: {e}")),
    }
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

/// O sistema, para o registro do aplicativo.
pub fn system_name() -> String {
    let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or("Linux").trim_matches('"').to_string();
    let session = if std::env::var_os("WAYLAND_DISPLAY").is_some() { "Wayland" } else { "X11" };
    format!("{name}, {session}")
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
    let pids = tree_of(&parent_pids(), std::process::id());
    let sizes: Vec<u64> = pids.iter().map(|&pid| pss_kb(pid)).collect();
    let cpu = |pid: &u32| fs::read_to_string(format!("/proc/{pid}/stat")).ok().and_then(|s| cpu_secs_from_stat(&s));
    SystemStats {
        ram_free_gb: field("MemAvailable"),
        ram_total_gb: field("MemTotal"),
        app_ram_mb: sizes.iter().sum::<u64>() as f64 / 1024.0,
        biggest_process_mb: sizes.iter().copied().max().unwrap_or(0) as f64 / 1024.0,
        app_cpu_secs: pids.iter().filter_map(cpu).sum(),
    }
}
