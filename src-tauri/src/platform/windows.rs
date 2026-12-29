use super::{Features, SystemStats, PAGE_TEXT_SCRIPT};
use crate::config::AppConfig;
use pokeidle_core::process::tree_of;
use std::collections::HashMap;
use std::path::PathBuf;
use tauri::{Webview, Window};
use webview2_com::ExecuteScriptCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_19, ICoreWebView2_8, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

/// O "Eco RAM" liga o modo de baixa memória do WebView2.
pub const FEATURES: Features = Features {
    eco_mode: true,
    reduce_animations_on_restart: true,
};

/// Precisa rodar antes de qualquer janela. Mantém os timers das contas escondidas em
/// velocidade normal e limita a memória do V8 para PCs com 8 GB.
pub fn init(config: &AppConfig) {
    const VAR: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";
    if std::env::var(VAR).is_err() {
        let mut args = String::from(
            "--disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows --js-flags=--max-old-space-size=384",
        );
        if config.reduce_animations {
            args.push_str(" --force-prefers-reduced-motion");
        }
        std::env::set_var(VAR, args);
    }
}

/// O nome antigo é mantido de propósito: trocar perderia os logins e a configuração já salvos.
pub fn data_root() -> PathBuf {
    std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("PokeIdleMulti")
}

/// No WebView2 isso só pode ser escolhido na abertura do app, em `init`.
pub fn set_reduce_animations(_reduce: bool) {}

/// No Windows isso já é resolvido para todas as telas em `init`.
pub fn keep_running_when_hidden(_wv: &Webview) {}

/// Minimizada, a janela não esconde as telas sozinha e elas continuariam desenhando.
pub fn is_minimized(win: &Window) -> bool {
    win.is_minimized().unwrap_or(false)
}

/// No Windows o evento de redimensionar já avisa que a janela foi minimizada.
pub fn watch_window_shown(_win: &Window, _on_change: impl Fn(bool) + 'static) {}

pub fn set_mute(wv: &Webview, muted: bool) {
    let _ = wv.with_webview(move |pw| unsafe {
        if let Ok(core) = pw.controller().CoreWebView2() {
            if let Ok(core8) = core.cast::<ICoreWebView2_8>() {
                let _ = core8.SetIsMuted(muted);
            }
        }
    });
}

pub fn set_low_memory(wv: &Webview, low: bool) {
    let _ = wv.with_webview(move |pw| unsafe {
        if let Ok(core) = pw.controller().CoreWebView2() {
            if let Ok(core19) = core.cast::<ICoreWebView2_19>() {
                let level = if low {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                };
                let _ = core19.SetMemoryUsageTargetLevel(level);
            }
        }
    });
}

/// Entrega o JSON de `PAGE_TEXT_SCRIPT`. Se a página travou, `done` nunca é chamado.
pub fn read_page_text(wv: &Webview, done: impl FnOnce(String) + Send + 'static) {
    let _ = wv.with_webview(move |pw| unsafe {
        if let Ok(core) = pw.controller().CoreWebView2() {
            let script = HSTRING::from(PAGE_TEXT_SCRIPT);
            let handler = ExecuteScriptCompletedHandler::create(Box::new(move |err, result| {
                if err.is_ok() {
                    // O WebView2 devolve o resultado como JSON, então o texto vem entre aspas.
                    if let Ok(json) = serde_json::from_str::<String>(&result) {
                        done(json);
                    }
                }
                Ok(())
            }));
            let _ = core.ExecuteScript(PCWSTR(script.as_ptr()), &handler);
        }
    });
}

pub fn notify(title: &str, body: &str) {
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

fn parent_pids() -> HashMap<u32, u32> {
    let mut parents = HashMap::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return parents;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Process32FirstW(snapshot, &mut entry).is_ok();
        while found {
            parents.insert(entry.th32ProcessID, entry.th32ParentProcessID);
            found = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    parents
}

fn working_set_bytes(pid: u32) -> usize {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return 0;
        };
        let mut pmc = PROCESS_MEMORY_COUNTERS::default();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let ok = GetProcessMemoryInfo(process, &mut pmc, size).is_ok();
        let _ = CloseHandle(process);
        if ok {
            pmc.WorkingSetSize
        } else {
            0
        }
    }
}

/// O total do app conta mais de uma vez a memória que os processos dividem entre si,
/// então fica um pouco acima do real.
pub fn read_system_stats() -> SystemStats {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let _ = unsafe { GlobalMemoryStatusEx(&mut mem) };
    let app_bytes: usize = tree_of(&parent_pids(), std::process::id())
        .into_iter()
        .map(working_set_bytes)
        .sum();
    SystemStats {
        ram_free_gb: mem.ullAvailPhys as f64 / GB,
        ram_total_gb: mem.ullTotalPhys as f64 / GB,
        app_ram_mb: app_bytes as f64 / (1024.0 * 1024.0),
    }
}
