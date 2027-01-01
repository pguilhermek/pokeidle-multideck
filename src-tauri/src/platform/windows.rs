use super::{Features, InstallOutcome, SystemStats, PAGE_TEXT_SCRIPT};
use crate::config::AppConfig;
use crate::diary;
use pokeidle_core::process::tree_of;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::utils::{config::BundleType, platform::bundle_type};
use tauri::webview::{NewWindowFeatures, WebviewBuilder};
use tauri::{AppHandle, Manager, Webview, WebviewWindow, WebviewWindowBuilder, Window, Wry};
use tauri_plugin_updater::Update;
use webview2_com::{ExecuteScriptCompletedHandler, GetProcessExtendedInfosCompletedHandler, ProcessFailedEventHandler, WindowCloseRequestedEventHandler};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Environment13, ICoreWebView2ProcessFailedEventArgs2, ICoreWebView2FrameInfo2, ICoreWebView2ProcessExtendedInfoCollection, ICoreWebView2_19,
    ICoreWebView2_2, ICoreWebView2_20, ICoreWebView2_8, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
use windows::core::{BOOL, Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, TerminateProcess, PROCESS_TERMINATE, PROCESS_QUERY_LIMITED_INFORMATION};

/// O "Eco RAM" liga o modo de baixa memória do WebView2.
pub const FEATURES: Features = Features {
    eco_mode: true,
    reduce_animations_on_restart: true,
};

static BROWSER_ARGS: OnceLock<String> = OnceLock::new();

/// Precisa rodar antes de qualquer janela. As opções ficam fixas até o app fechar, porque o
/// WebView2 recusa abrir a mesma conta com opções diferentes.
pub fn init(config: &AppConfig) {
    let mut args = String::from(
        // Os três primeiros `ms*` e o autoplay são o que o Tauri usa por padrão e que se perde ao
        // informar outras opções. Sem o DocumentPictureInPicture, o chat solto do jogo abre como
        // janela comum do app, igual ao Linux, em vez de depender de um recurso do Chrome.
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,DocumentPictureInPictureAPI \
         --autoplay-policy=no-user-gesture-required \
         --disable-background-timer-throttling \
         --disable-renderer-backgrounding \
         --disable-backgrounding-occluded-windows \
         --process-per-site \
         --js-flags=--max-old-space-size=1536",
    );
    if config.reduce_animations {
        args.push_str(" --force-prefers-reduced-motion");
    }
    let _ = BROWSER_ARGS.set(args);
}

/// Mantém os timers das contas escondidas em velocidade normal, põe as contas no mesmo processo
/// (`--process-per-site`) e limita a memória do JavaScript, que é a soma das quatro.
/// Vai em cada tela porque a variável WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS nem sempre é aceita.
pub fn browser_args() -> &'static str {
    BROWSER_ARGS.get().map(String::as_str).unwrap_or_default()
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

/// Um processo de página novo nasce sem saber que a conta está escondida e continua desenhando,
/// um quadro por segundo. Repetir o "esconder" não basta, porque o WebView2 ignora o que não muda.
pub fn stay_hidden(wv: &Webview) {
    let _ = wv.with_webview(|pw| unsafe {
        let controller = pw.controller();
        let mut visible = BOOL::default();
        if controller.IsVisible(&mut visible).is_ok() && !visible.as_bool() {
            let _ = controller.SetIsVisible(true);
            let _ = controller.SetIsVisible(false);
        }
    });
}

/// Aqui quem junta as contas é o `--process-per-site`, em `init`.
pub fn share_process(builder: WebviewBuilder<Wry>, _open: Option<Webview>) -> WebviewBuilder<Wry> {
    builder
}

/// O WebView2 não recarrega uma página travada nem tem um "encerrar", então o processo dela é
/// achado pela lista do próprio WebView2 e encerrado pelo Windows.
pub fn end_page_process(wv: &Webview) {
    let _ = wv.with_webview(|pw| unsafe {
        let result = (|| -> windows::core::Result<()> {
            let core = pw.controller().CoreWebView2()?;
            let mut frame = 0;
            core.cast::<ICoreWebView2_20>()?.FrameId(&mut frame)?;
            let environment = core.cast::<ICoreWebView2_2>()?.Environment()?.cast::<ICoreWebView2Environment13>()?;
            let handler = GetProcessExtendedInfosCompletedHandler::create(Box::new(move |err, processes| {
                err?;
                if let Some(pid) = processes.map(|p| pid_drawing(&p, frame)).transpose()?.flatten() {
                    terminate(pid)?;
                }
                Ok(())
            }));
            environment.GetProcessExtendedInfos(&handler)
        })();
        if let Err(e) = result {
            diary::failure("encerrar a página travada", e);
        }
    });
}

unsafe fn pid_drawing(processes: &ICoreWebView2ProcessExtendedInfoCollection, frame: u32) -> windows::core::Result<Option<u32>> {
    let mut count = 0;
    processes.Count(&mut count)?;
    for i in 0..count {
        let process = processes.GetValueAtIndex(i)?;
        // O iterador não segura a lista: se ela for solta antes dele, o WebView2 lê memória já
        // liberada e derruba o app.
        let list = process.AssociatedFrameInfos()?;
        let frames = list.GetIterator()?;
        let mut more = BOOL::default();
        frames.HasCurrent(&mut more)?;
        while more.as_bool() {
            let mut id = 0;
            frames.GetCurrent()?.cast::<ICoreWebView2FrameInfo2>()?.FrameId(&mut id)?;
            if id == frame {
                let mut pid = 0;
                process.ProcessInfo()?.ProcessId(&mut pid)?;
                return Ok(Some(pid as u32));
            }
            frames.MoveNext(&mut more)?;
        }
    }
    Ok(None)
}

unsafe fn terminate(pid: u32) -> windows::core::Result<()> {
    let process = OpenProcess(PROCESS_TERMINATE, false, pid)?;
    let result = TerminateProcess(process, 1);
    let _ = CloseHandle(process);
    result
}

/// Avisa quando o processo da página acaba ou para de responder, e por quê.
pub fn on_page_process_end(wv: &Webview, ended: impl Fn(String) + Send + 'static) {
    let _ = wv.with_webview(move |pw| unsafe {
        let Ok(core) = pw.controller().CoreWebView2() else { return };
        let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = Default::default();
            args.ProcessFailedKind(&mut kind)?;
            let (mut reason, mut code) = (Default::default(), 0);
            if let Ok(more) = args.cast::<ICoreWebView2ProcessFailedEventArgs2>() {
                more.Reason(&mut reason)?;
                more.ExitCode(&mut code)?;
            }
            // Os números são os da documentação do WebView2: COREWEBVIEW2_PROCESS_FAILED_KIND e _REASON.
            let which = match kind.0 {
                0 => "o navegador inteiro".into(),
                1 => "o do jogo".into(),
                2 => "o do jogo parou de responder".into(),
                6 => "o de vídeo, que volta sozinho".into(),
                other => format!("tipo {other}"),
            };
            let why = match reason.0 {
                2 => "encerrado".into(),
                3 => "quebrou".into(),
                5 => "faltou memória".into(),
                other => format!("motivo {other}"),
            };
            ended(format!("{which}: {why}, código {code}"));
            Ok(())
        }));
        let mut token = 0;
        let _ = core.add_ProcessFailed(&handler, &mut token);
    });
}

/// Liga a janela nova à página que a pediu: mesmo login, e as duas conseguem conversar.
pub fn link_to_opener<'a>(
    builder: WebviewWindowBuilder<'a, Wry, AppHandle>,
    features: &NewWindowFeatures,
) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    builder.with_environment(features.opener().environment.clone())
}

/// Fecha a janela quando a página se fecha. Sem isso, sobraria uma janela vazia.
pub fn follow_page(window: &WebviewWindow) {
    let closed = window.clone();
    let _ = window.with_webview(move |pw| unsafe {
        if let Ok(core) = pw.controller().CoreWebView2() {
            let handler = WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                let _ = closed.close();
                Ok(())
            }));
            let mut token = 0;
            let _ = core.add_WindowCloseRequested(&handler, &mut token);
        }
    });
}

/// Minimizada, a janela não esconde as telas sozinha e elas continuariam desenhando.
pub fn is_minimized(win: &Window) -> bool {
    win.is_minimized().unwrap_or(false)
}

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
                // O WebView2 devolve o resultado como JSON, então o texto vem entre aspas; "null" é erro do script.
                match err.map(|_| serde_json::from_str::<String>(&result)) {
                    Ok(Ok(json)) => done(json),
                    Ok(Err(_)) => diary::failure("ler a página", "o script não devolveu um texto"),
                    Err(e) => diary::failure("ler a página", e),
                }
                Ok(())
            }));
            let _ = core.ExecuteScript(PCWSTR(script.as_ptr()), &handler);
        }
    });
}

/// O título e o texto vão por variáveis de ambiente, e não dentro do comando, porque podem trazer nomes
/// vindos do jogo, e o PowerShell trata até aspas curvas como fim de texto.
const TOAST_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
$xml = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02)
$nodes = $xml.GetElementsByTagName('text')
[void]$nodes.Item(0).AppendChild($xml.CreateTextNode($env:MULTIDECK_TITLE))
[void]$nodes.Item(1).AppendChild($xml.CreateTextNode($env:MULTIDECK_BODY))
if ($env:MULTIDECK_PASSING) {
    $audio = $xml.CreateElement('audio')
    $audio.SetAttribute('silent', 'true')
    [void]$xml.DocumentElement.AppendChild($audio)
}
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
if ($env:MULTIDECK_PASSING) { $toast.ExpirationTime = [DateTimeOffset]::Now.AddMinutes(2) }
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('PokeIdle MultiDeck').Show($toast)
"#;

/// `passing`: some sozinha, sem som e sem ficar guardada na central de notificações.
pub fn notify(title: &str, body: &str, passing: bool) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    /// Cada aviso abre um PowerShell; um por vez não pesa no jogo.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    let mut command = std::process::Command::new("powershell");
    command
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", TOAST_SCRIPT])
        .env("MULTIDECK_TITLE", title)
        .env("MULTIDECK_BODY", body)
        .creation_flags(CREATE_NO_WINDOW);
    if passing {
        command.env("MULTIDECK_PASSING", "1");
    }
    std::thread::spawn(move || {
        let _turn = ONE_AT_A_TIME.lock();
        match command.output() {
            Ok(out) if out.status.success() => {}
            Ok(out) => diary::failure("mostrar a notificação", String::from_utf8_lossy(&out.stderr)),
            Err(e) => diary::failure("mostrar a notificação", e),
        }
    });
}

/// Só a cópia instalada sabe se atualizar; uma feita com `cargo run` não.
pub fn can_update() -> bool {
    matches!(bundle_type(), Some(BundleType::Nsis))
}

/// O instalador precisa do app fechado, e o `install` encerra o processo assim que o abre.
pub fn install_update(app: &AppHandle, update: &Update, bytes: &[u8], reopen: bool) -> InstallOutcome {
    // Fecha as páginas antes, com folga, para o WebView2 gravar os logins no disco.
    for (label, wv) in app.webviews() {
        if label != "shell" {
            let _ = wv.close();
        }
    }
    std::thread::sleep(Duration::from_millis(1500));
    match update.clone().restart_after_install(reopen).install(bytes) {
        Ok(()) => InstallOutcome::Installed,
        Err(e) => {
            diary::failure("instalar a atualização", &e);
            // As contas já foram fechadas; reabrir o app as traz de volta na mesma versão.
            if reopen {
                app.restart();
            }
            InstallOutcome::Failed(e.to_string())
        }
    }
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

/// O sistema, para o registro do aplicativo.
pub fn system_name() -> String {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    // "/u": resposta em UTF-16. Sem isso, os acentos vêm na tabela antiga do DOS.
    let out = std::process::Command::new("cmd").args(["/u", "/c", "ver"]).creation_flags(CREATE_NO_WINDOW).output();
    let read = |bytes: &[u8]| String::from_utf16_lossy(&bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>());
    out.map(|o| read(&o.stdout).trim().to_string()).unwrap_or_else(|_| "Windows".into())
}

/// Só a memória que é do processo, o mesmo número do Gerenciador de Tarefas. A que os processos do
/// motor web dividem entre si entraria várias vezes na soma. Junto vai o tempo de processador, em segundos.
fn usage(pid: u32) -> (usize, f64) {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (0, 0.0);
        };
        let mut ex = PROCESS_MEMORY_COUNTERS_EX2::default();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let _ = GetProcessMemoryInfo(process, (&raw mut ex).cast(), size);
        let mut bytes = ex.PrivateWorkingSetSize;
        if bytes == 0 {
            // O Windows 10 sem as atualizações de 2023 não informa a parte privada. Ali fica o total
            // do processo, que passa do real.
            let mut pmc = PROCESS_MEMORY_COUNTERS::default();
            let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            let _ = GetProcessMemoryInfo(process, &mut pmc, size);
            bytes = pmc.WorkingSetSize;
        }
        let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
        let _ = GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user);
        // O Windows conta em intervalos de 100 nanossegundos.
        let secs = |t: FILETIME| (((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64) as f64 / 1e7;
        let _ = CloseHandle(process);
        (bytes, secs(kernel) + secs(user))
    }
}

pub fn read_system_stats() -> SystemStats {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let _ = unsafe { GlobalMemoryStatusEx(&mut mem) };
    let processes: Vec<(usize, f64)> = tree_of(&parent_pids(), std::process::id()).into_iter().map(usage).collect();
    const MB: f64 = 1024.0 * 1024.0;
    SystemStats {
        ram_free_gb: mem.ullAvailPhys as f64 / GB,
        ram_total_gb: mem.ullTotalPhys as f64 / GB,
        app_ram_mb: processes.iter().map(|p| p.0).sum::<usize>() as f64 / MB,
        biggest_process_mb: processes.iter().map(|p| p.0).max().unwrap_or(0) as f64 / MB,
        app_cpu_secs: processes.iter().map(|p| p.1).sum(),
    }
}
