mod alerts;
mod config;
mod diary;
mod platform;
mod popups;
mod update;
mod wiki;

use alerts::{send_discord_webhook, AlertEvent};
use config::{app_log, load_config, load_hunts, load_session, load_votes, hxh_log, needs_new_logins, profile_dir, save_config as persist_config, save_hunts, save_session as persist_session, save_votes,
    AppConfig, LayoutRequest, Session};
use pokeidle_core::captures::{notices, CaptureTracker};
use pokeidle_core::diary::{alert_title, AccountWatch, Condition, Event, Kind};
use pokeidle_core::faints::{FaintTracker, LogLine};
use pokeidle_core::hunts::{game_day, History, HuntMeter, HuntSummary, Situation};
use pokeidle_core::logbook::{header, Logbook, Stretch};
use pokeidle_core::logfile;
use pokeidle_core::parser::{parse_page, read_hunt_list, Area, Page, SlotTelemetry};
use pokeidle_core::planner::{Outlook, Planner};
use pokeidle_core::vote::{VoteNotice, VoteReading, VoteTracker};
use pokeidle_core::watchdog::{Decision, WatchdogSettings, WatchdogSlot};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::{PageLoadEvent, Webview, WebviewBuilder};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State, Url, WebviewUrl,
    WindowBuilder, WindowEvent,
};

const TOP_BAR_H: f64 = 74.0;
const BOT_BAR_H: f64 = 26.0;
const DRAWER_W: f64 = 360.0;
const LIVES_CHROME_H: f64 = 68.0;
const GAP: f64 = 2.0;
const SAVE_HUNTS_EVERY: Duration = Duration::from_secs(30);
/// As contas do HxH se repetem neste intervalo, ou antes se a conta mudar de nível, de hunt ou de Pokemon.
const PLAN_EVERY: Duration = Duration::from_secs(30);

struct SharedState {
    config: Mutex<AppConfig>,
    layout: Mutex<LayoutRequest>,
    active_slots: Mutex<[bool; 4]>,
    watchdog: Mutex<[WatchdogSlot; 4]>,
    /// As contas abertas, para o registro do aplicativo.
    watches: Mutex<[Option<AccountWatch>; 4]>,
    hunts: Mutex<HuntTracker>,
    /// Separado de `hunts` porque a primeira conta de cada Pokemon demora cerca de 1 segundo.
    planners: [Mutex<Plan>; 4],
    /// Última recomendação de cada conta.
    outlooks: Mutex<[Option<Outlook>; 4]>,
    logbooks: Mutex<[Logbook; 4]>,
    /// Uma gravação por vez no registro do HxH.
    log_file: Mutex<()>,
    votes: Mutex<[VoteTracker; 4]>,
    captures: Mutex<[CaptureTracker; 4]>,
    faints: Mutex<[FaintTracker; 4]>,
    quitting: Mutex<bool>,
    in_tray: Mutex<bool>,
    /// Preferência "Eco RAM" de cada conta, aplicada quando ela está na tela.
    eco: Mutex<[bool; 4]>,
    /// Último estado aplicado a cada conta: na tela ou em stand-by.
    on_screen: Mutex<[Option<bool>; 4]>,
    /// Serializa abrir/fechar WebViews. Só pode ser travado em comandos `async`:
    /// travar na thread da janela congelaria o app.
    webview_ops: Mutex<()>,
}

/// Rendimento medido por hunt, só com o que as contas já mostram na tela.
struct HuntTracker {
    meters: [HuntMeter; 4],
    history: History,
    unsaved: bool,
}

/// O que é preciso para refazer as contas do HxH de uma conta.
#[derive(Default)]
struct Plan {
    planner: Planner,
    made_at: Option<(Instant, Situation)>,
}

#[derive(Serialize)]
struct HuntReport {
    hunts: Vec<HuntSummary>,
    outlook: Option<Outlook>,
    /// Quantas hunts o app já viu no jogo.
    known: usize,
}

fn slot_label(slot_id: u8) -> String {
    format!("slot-{slot_id}")
}

/// O endereço que o multi do próprio jogo usa para cada conta: o jogo guarda um login por número.
fn account_url(slot_id: u8) -> Result<Url, String> {
    // Só a cópia de teste troca o endereço, e ela é sempre compilada sem `--release`.
    let game = std::env::var("MULTIDECK_GAME_URL").ok().filter(|_| cfg!(debug_assertions));
    let game = game.as_deref().unwrap_or("https://pokeidle.io/app");
    Url::parse(&format!("{game}?conta={slot_id}")).map_err(|e| e.to_string())
}

/// Uma conta já aberta, para a próxima entrar no mesmo processo do motor web que ela.
fn open_account(app: &AppHandle) -> Option<Webview> {
    (1..=4).find_map(|id| app.get_webview(&slot_label(id)))
}

#[derive(Deserialize)]
struct RawDomSnapshot {
    #[serde(flatten)]
    page: Page,
    nick: String,
    /// Histórico de capturas, como o jogo o gravou.
    captures: String,
    /// Linhas que o registro da hunt mostrou desde a última leitura.
    log: Vec<LogLine>,
    vote: Option<VoteReading>,
}

/// Lê o texto da página, sem alterar nada nela, e passa pelo parser e pelo watchdog.
fn read_slot_snapshot(app: AppHandle, state: Arc<SharedState>, slot_id: u8) {
    let Some(wv) = app.get_webview(&slot_label(slot_id)) else {
        return;
    };
    let asked = Instant::now();
    platform::read_page_text(&wv, move |json| match serde_json::from_str::<RawDomSnapshot>(&json) {
        Ok(snap) => {
            diary::on_answer(asked.elapsed());
            let mut telemetry = parse_page(slot_id, &snap.page);
            {
                let mut hunts = state.hunts.lock().unwrap();
                let is_new = hunts.history.complete(&mut telemetry.active, snap.page.sheet.as_ref(), &snap.captures);
                hunts.unsaved |= is_new;
            }
            watch_account(&state, &telemetry, &snap.page);
            check_vote(&app, &state, &telemetry, snap.vote.as_ref());
            check_captures(&state, slot_id, &snap);
            check_faints(&app, &state, slot_id, &snap);
            process_telemetry(&app, &state, telemetry, read_hunt_list(&snap.page.map), &snap.log);
        }
        // A mensagem completa poderia trazer um pedaço da página.
        Err(e) => {
            state.watchdog.lock().unwrap()[(slot_id - 1) as usize].on_answer();
            let why = format!("{:?}, coluna {}", e.classify(), e.column());
            diary::log(Event::new(Kind::Failure, "entender a página").account(slot_id).detail(why));
        }
    });
}

/// Anota no registro do aplicativo quando a conta muda de situação ou a página deixa de mostrar um dado.
fn watch_account(state: &SharedState, t: &SlotTelemetry, page: &Page) {
    let mut watches = state.watches.lock().unwrap();
    let Some(watch) = &mut watches[(t.slot_id - 1) as usize] else { return };
    let now = Instant::now();
    for event in watch.on_condition(Condition::of(t), now).into_iter().chain(watch.on_page(t, page, now)) {
        diary::log(event.account(t.slot_id));
    }
}

fn emit_alert(app: &AppHandle, cfg: &AppConfig, slot_id: u8, level: &str, title: &str, msg: &str) {
    let ev = AlertEvent::now(slot_id, level, msg);
    let _ = app.emit_to("shell", "slot-alert", &ev);
    diary::log(Event::new(Kind::Alert, alert_title(title)).account(slot_id));

    if cfg.desktop_notifications {
        platform::notify(title, msg, false);
    }

    if !cfg.discord_webhook_url.trim().is_empty() {
        let url = cfg.discord_webhook_url.clone();
        let t = title.to_string();
        let m = msg.to_string();
        let color = match level {
            "err" => 0xEF4444,
            "warn" => 0xF59E0B,
            _ => 0x22C55E,
        };
        tauri::async_runtime::spawn(async move {
            if let Err(e) = send_discord_webhook(&url, &t, &m, color).await {
                diary::failure("avisar no Discord", e);
            }
        });
    }
}

fn watchdog_settings(cfg: &AppConfig) -> WatchdogSettings {
    WatchdogSettings {
        alert_conflict: cfg.alert_conflict,
        alert_disconnect: cfg.alert_disconnect,
        auto_reload_stuck: cfg.auto_reload_stuck,
        idle_alert_minutes: cfg.idle_alert_minutes,
        // Para o watchdog, mínimo 0 é alerta desligado.
        min_potions: if cfg.alert_potions { cfg.min_potions } else { 0 },
        min_pokeballs: if cfg.alert_pokeballs { cfg.min_pokeballs } else { 0 },
        min_revives: if cfg.alert_revives { cfg.min_revives } else { 0 },
    }
}

fn slot_name(cfg: &AppConfig, slot_id: u8, trainer: &str) -> String {
    let nickname = &cfg.nicknames[(slot_id - 1) as usize];
    if !nickname.is_empty() {
        nickname.clone()
    } else if !trainer.is_empty() {
        trainer.to_string()
    } else {
        format!("Slot {slot_id}")
    }
}

fn apply_decision(app: &AppHandle, cfg: &AppConfig, slot_id: u8, decision: Decision) {
    for a in decision.alerts {
        emit_alert(app, cfg, slot_id, a.level, &a.title, &a.message);
    }
    if decision.reload {
        if let Some(wv) = app.get_webview(&slot_label(slot_id)) {
            let _ = wv.reload();
        }
    }
}

fn today() -> i64 {
    game_day(chrono::Utc::now().timestamp())
}

fn process_telemetry(app: &AppHandle, state: &Arc<SharedState>, t: SlotTelemetry, areas: Vec<Area>, log: &[LogLine]) {
    let slot = (t.slot_id - 1) as usize;
    let mut done = None;
    let cfg = state.config.lock().unwrap().clone();
    {
        let mut guard = state.hunts.lock().unwrap();
        let HuntTracker { meters, history, unsaved } = &mut *guard;
        *unsaved |= history.learn_areas(areas);
        if let Some(day_type) = t.day_type {
            *unsaved |= history.learn_day_type(today(), day_type);
        }
        let sample = meters[slot].on_telemetry(&t, Instant::now());
        if let Some(now) = meters[slot].situation() {
            let unix_secs = chrono::Utc::now().timestamp();
            done = state.logbooks.lock().unwrap()[slot].on_reading(&t, sample.as_ref(), log, now, history, unix_secs);
        }
        if let Some(sample) = sample {
            history.add(sample, today());
            *unsaved = true;
        }
    }
    let _ = app.emit_to("shell", "slot-telemetry", &t);

    let name = slot_name(&cfg, t.slot_id, &t.trainer);
    let (app_bg, state_bg, slot_id, slot) = (app.clone(), state.clone(), t.slot_id, name.clone());
    std::thread::spawn(move || {
        if let Some(stretch) = done {
            write_log(&app_bg, &state_bg, slot_id, &stretch);
        }
        plan_hunts(&app_bg, &state_bg, slot_id, &slot);
    });
    let decision = state.watchdog.lock().unwrap()[(t.slot_id - 1) as usize].on_telemetry(
        &t,
        &name,
        &watchdog_settings(&cfg),
        Instant::now(),
    );
    apply_decision(app, &cfg, t.slot_id, decision);
}

/// Grava uma linha do registro do HxH. Simula a luta, então não chamar na leitura da página.
fn write_log(app: &AppHandle, state: &SharedState, slot_id: u8, stretch: &Stretch) {
    let row = stretch.row(&app.package_info().version.to_string(), slot_id, diary::local_time);
    let _one = state.log_file.lock().unwrap();
    if let Err(e) = hxh_log().append(&diary::stamped_header(&header()), &diary::stamped(&row)) {
        diary::failure("gravar o registro do HxH", e);
    }
}

/// Grava o que cada conta fez desde a última linha e espera os dois registros chegarem ao disco.
pub(crate) fn flush_log(app: &AppHandle) {
    let state = app.state::<Arc<SharedState>>();
    for slot_id in 1..=4u8 {
        let open = state.logbooks.lock().unwrap()[(slot_id - 1) as usize].close();
        if let Some(stretch) = open {
            write_log(app, &state, slot_id, &stretch);
        }
    }
    diary::flush();
}

#[derive(Serialize)]
struct SavedLog {
    path: String,
    rows: usize,
}

/// Salva em Downloads um arquivo com o registro do aplicativo e, embaixo, o do HxH, para a pessoa enviar a quem quiser. O app não envia nada.
#[tauri::command]
async fn save_log(app: AppHandle) -> Result<SavedLog, String> {
    flush_log(&app);
    let dir = app.path().download_dir().ok().filter(|d| d.is_dir()).or_else(|| app.path().home_dir().ok());
    let dir = dir.ok_or("Não achei a pasta Downloads.")?;
    let path = dir.join(format!("registro-multideck-{}.csv", chrono::Local::now().format("%Y-%m-%d-%Hh%M")));
    let state = app.state::<Arc<SharedState>>();
    let _one = state.log_file.lock().unwrap();
    let rows = logfile::export(&[app_log(), hxh_log()], &path).map_err(|e| format!("Não consegui salvar em {}: {e}", dir.display()))?;
    Ok(SavedLog { path: path.display().to_string(), rows })
}

/// Uma falha da interface, para o registro do aplicativo.
#[tauri::command]
fn report_ui_error(place: String, message: String) {
    diary::failure(&format!("interface: {place}"), message);
}

/// Refaz as contas do HxH de uma conta, fora da leitura da página, e avisa se a hora da troca chegou.
fn plan_hunts(app: &AppHandle, state: &Arc<SharedState>, slot_id: u8, name: &str) {
    let slot = (slot_id - 1) as usize;
    // A leitura anterior ainda está nas contas: a próxima tenta de novo.
    let Ok(mut plan) = state.planners[slot].try_lock() else { return };
    let (history, situation) = {
        let hunts = state.hunts.lock().unwrap();
        let Some(situation) = hunts.meters[slot].situation() else { return };
        let recent = plan.made_at.as_ref().is_some_and(|(at, old)| at.elapsed() < PLAN_EVERY && old.is_like(situation));
        if recent {
            return;
        }
        (hunts.history.clone(), situation.clone())
    };
    let now = chrono::Utc::now().timestamp();
    let outlook = plan.planner.outlook(&history, &situation, now);
    let cfg = state.config.lock().unwrap().clone();
    if let Some(notice) = cfg.alert_better_hunt.then(|| plan.planner.notice(&outlook, now)).flatten() {
        emit_alert(app, &cfg, slot_id, "info", &format!("{} ({name})", notice.title), &format!("Slot {slot_id} ({name}): {}", notice.text));
    }
    plan.made_at = Some((Instant::now(), situation));
    state.logbooks.lock().unwrap()[slot].on_outlook(&outlook);
    state.outlooks.lock().unwrap()[slot] = Some(outlook);
    let _ = app.emit_to("shell", "hunts-updated", slot_id);
}

/// Uma página travada não obedece a um recarregar comum. Encerra o processo dela e recarrega também
/// as outras contas que pararam de responder, que estavam nesse processo.
fn restart_frozen_process(app: &AppHandle, state: &Arc<SharedState>, slot_id: u8, now: Instant) {
    let mut stopped = Vec::new();
    {
        let mut watchdog = state.watchdog.lock().unwrap();
        for id in 1..=4u8 {
            let slot = &mut watchdog[(id - 1) as usize];
            if id == slot_id || slot.is_silent(now) {
                slot.reloaded_with_another(now);
                stopped.extend(app.get_webview(&slot_label(id)));
            }
        }
    }
    if let Some(wv) = app.get_webview(&slot_label(slot_id)) {
        platform::end_page_process(&wv);
    }
    std::thread::spawn(move || {
        // Folga para o processo terminar; antes disso o recarregar se perderia.
        std::thread::sleep(Duration::from_secs(1));
        for wv in stopped {
            let _ = wv.reload();
        }
    });
}

/// Avisa quando o voto da conta libera. Votar é sempre com a pessoa.
fn check_vote(app: &AppHandle, state: &Arc<SharedState>, t: &SlotTelemetry, reading: Option<&VoteReading>) {
    let cfg = state.config.lock().unwrap().clone();
    let in_game = !(t.is_login || t.is_blank || t.is_conflict || t.is_reconnecting);
    let notice = {
        let mut votes = state.votes.lock().unwrap();
        let tracker = &mut votes[(t.slot_id - 1) as usize];
        let before = tracker.record.clone();
        let now = chrono::Utc::now().timestamp();
        let notice = tracker.on_reading(reading.filter(|_| in_game), cfg.alert_vote, now);
        let tracker_opened = tracker.opened.take();
        if tracker.record != before {
            if let Err(e) = save_votes(&votes.each_ref().map(|v| v.record.clone())) {
                diary::failure("gravar as votações", e);
            }
        }
        if let Some((expected, exact)) = tracker_opened {
            let source = if exact { "horário do jogo" } else { "um dia depois" };
            // Os segundos são o atraso. O jogo só atualiza a marca do voto ao conectar ou ao abrir a janela dele.
            let detail = format!("o app esperava para {} ({source})", diary::local_time(expected));
            diary::log(Event::new(Kind::Vote, "voto liberado no jogo").account(t.slot_id).detail(detail).secs((now - expected) as f64));
        }
        notice
    };
    let Some(notice) = notice else { return };
    let name = slot_name(&cfg, t.slot_id, reading.map_or("", |r| &r.nick));
    let detail = match notice {
        VoteNotice::Open => "já pode votar no IdleHub.io",
        VoteNotice::ProbablyOpen => "já deve poder votar no IdleHub.io, porque passou um dia desde a última conferência",
    };
    let msg = format!("Slot {} ({name}) {detail}. Abra o Vote & Ganhe no jogo.", t.slot_id);
    emit_alert(app, &cfg, t.slot_id, "info", &format!("💎 Votação liberada ({name})"), &msg);
}

/// Uma notificação do sistema para cada captura. Não vai para a lista de alertas nem para o Discord,
/// porque esconderia os alertas que pedem alguma ação.
fn check_captures(state: &Arc<SharedState>, slot_id: u8, snap: &RawDomSnapshot) {
    // Lê mesmo com o aviso desligado, para ligar depois não mostrar capturas antigas.
    let new = state.captures.lock().unwrap()[(slot_id - 1) as usize].on_reading(&snap.captures);
    let cfg = state.config.lock().unwrap().clone();
    if !(cfg.notify_captures && cfg.desktop_notifications) {
        return;
    }
    let account = match slot_name(&cfg, slot_id, &snap.nick) {
        name if name == format!("Slot {slot_id}") => format!("Conta {slot_id}"),
        name => format!("Conta {slot_id} · {name}"),
    };
    for n in notices(&account, &new) {
        platform::notify(&n.title, &n.body, !n.shiny);
    }
}

fn check_faints(app: &AppHandle, state: &Arc<SharedState>, slot_id: u8, snap: &RawDomSnapshot) {
    let cfg = state.config.lock().unwrap().clone();
    let name = slot_name(&cfg, slot_id, &snap.nick);
    let alert = state.faints.lock().unwrap()[(slot_id - 1) as usize].on_lines(&snap.log, slot_id, &name, Instant::now());
    if let Some(a) = alert.filter(|_| cfg.alert_faint) {
        emit_alert(app, &cfg, slot_id, a.level, &a.title, &a.message);
    }
}

/// Pede uma leitura de cada conta ativa e trata as que pararam de responder.
fn poll_active_slots(app: &AppHandle, state: &Arc<SharedState>) {
    let active = *state.active_slots.lock().unwrap();
    let cfg = state.config.lock().unwrap().clone();
    for slot_id in 1..=4u8 {
        let idx = (slot_id - 1) as usize;
        if !active[idx] {
            continue;
        }
        let now = Instant::now();
        let decision = {
            let mut guard = state.watchdog.lock().unwrap();
            let d = guard[idx].check_unresponsive(
                slot_id,
                &slot_name(&cfg, slot_id, ""),
                &watchdog_settings(&cfg),
                now,
            );
            d
        };
        let silent = state.watchdog.lock().unwrap()[idx].is_silent(now);
        if let Some(watch) = state.watches.lock().unwrap()[idx].as_mut().filter(|_| silent || decision.reload) {
            if let Some(event) = watch.on_condition(Condition::Silent, now) {
                diary::log(event.account(slot_id));
            }
        }
        let frozen = decision.reload;
        apply_decision(app, &cfg, slot_id, Decision { reload: false, ..decision });
        if frozen {
            restart_frozen_process(app, state, slot_id, now);
        }
        state.watchdog.lock().unwrap()[idx].on_poll_sent(now);
        read_slot_snapshot(app.clone(), state.clone(), slot_id);
    }
}

/// Só a conta na tela é desenhada e usa memória à vontade. As outras ficam em stand-by:
/// continuam conectadas e com os timers ativos, mas sem desenhar e em baixa memória.
fn set_slot_on_screen(app: &AppHandle, slot_id: u8, on_screen: bool) {
    let Some(wv) = app.get_webview(&slot_label(slot_id)) else {
        return;
    };
    let _ = if on_screen { wv.show() } else { wv.hide() };

    let state = app.state::<Arc<SharedState>>();
    let idx = (slot_id - 1) as usize;
    let previous = state.on_screen.lock().unwrap()[idx].replace(on_screen);
    if previous != Some(on_screen) {
        apply_memory_level(app);
    }
}

/// O nível de memória vale para o processo, que as contas dividem: economizar por causa de uma conta
/// escondida deixaria lenta a que está na tela. Só economiza quando nenhuma precisa de velocidade.
fn apply_memory_level(app: &AppHandle) {
    let state = app.state::<Arc<SharedState>>();
    let eco = *state.eco.lock().unwrap();
    let on_screen = *state.on_screen.lock().unwrap();
    let open: Vec<(usize, Webview)> =
        (0..4).filter_map(|i| Some((i, app.get_webview(&slot_label(i as u8 + 1))?))).collect();
    let low = open.iter().all(|(i, _)| on_screen[*i] != Some(true) || eco[*i]);
    for (_, wv) in &open {
        platform::set_low_memory(wv, low);
    }
}

fn show_main_window(app: &AppHandle) {
    let Some(win) = app.get_window("main") else {
        return;
    };
    let _ = win.unminimize();
    let _ = win.show();
    let _ = win.set_focus();
    let state = app.state::<Arc<SharedState>>();
    *state.in_tray.lock().unwrap() = false;
    let layout = state.layout.lock().unwrap().clone();
    apply_layout_internal(app, &layout);
}

fn apply_layout_internal(app: &AppHandle, req: &LayoutRequest) {
    let Some(win) = app.get_window("main") else {
        return;
    };
    let in_tray = *app.state::<Arc<SharedState>>().in_tray.lock().unwrap();
    if in_tray || platform::is_minimized(&win) {
        for slot_id in 1..=4u8 {
            set_slot_on_screen(app, slot_id, false);
        }
        // O som da live continua; só a imagem deixa de ser desenhada.
        if let Some(lives_wv) = app.get_webview("lives") {
            let _ = lives_wv.hide();
        }
        wiki::place(app, 0.0, 0.0, false);
        return;
    }
    let Ok(phys_size) = win.inner_size() else {
        return;
    };
    let scale = win.scale_factor().unwrap_or(1.0);
    let win_w = (phys_size.width as f64 / scale).max(400.0);
    let win_h = (phys_size.height as f64 / scale).max(300.0);

    // Keep shell always filling the entire native window
    if let Some(shell) = app.get_webview("shell") {
        let _ = shell.set_position(LogicalPosition::new(0.0, 0.0));
        let _ = shell.set_size(LogicalSize::new(win_w, win_h));
    }

    let drawer_w = match req.drawer.as_str() {
        "dashboard" | "hxh" | "lives" => DRAWER_W,
        "wiki" => wiki::DRAWER_W,
        _ => 0.0,
    };
    let avail_w = (win_w - drawer_w - GAP * 2.0).max(100.0);
    let avail_h = (win_h - TOP_BAR_H - BOT_BAR_H - GAP * 2.0).max(100.0);
    let ox = GAP;
    let oy = TOP_BAR_H + GAP;

    // Position Lives webview if drawer == "lives" and not blocked by modal overlay
    if let Some(lives_wv) = app.get_webview("lives") {
        if !req.overlay_open && req.drawer == "lives" && req.lives_loaded {
            let lx = win_w - DRAWER_W + 1.0;
            let ly = TOP_BAR_H + LIVES_CHROME_H;
            let lw = (DRAWER_W - 2.0).max(100.0);
            let lh = (win_h - TOP_BAR_H - BOT_BAR_H - LIVES_CHROME_H).max(80.0);
            let _ = lives_wv.set_position(LogicalPosition::new(lx, ly));
            let _ = lives_wv.set_size(LogicalSize::new(lw, lh));
            let _ = lives_wv.show();
        } else {
            let _ = lives_wv.hide();
        }
    }
    wiki::place(app, win_w, win_h, !req.overlay_open && req.drawer == "wiki");

    // Compute slot rects for visible_slots
    let mut rects: HashMap<u8, (f64, f64, f64, f64)> = HashMap::new();
    let vis = &req.visible_slots;

    match req.layout.as_str() {
        "1x1" => {
            if let Some(&id) = vis.first() {
                rects.insert(id, (ox, oy, avail_w, avail_h));
            }
        }
        "1x2" => {
            let half_w = (avail_w - GAP) / 2.0;
            if let Some(&a) = vis.first() {
                rects.insert(a, (ox, oy, half_w, avail_h));
            }
            if let Some(&b) = vis.get(1) {
                rects.insert(b, (ox + half_w + GAP, oy, half_w, avail_h));
            }
        }
        "2x1" => {
            let half_h = (avail_h - GAP) / 2.0;
            if let Some(&a) = vis.first() {
                rects.insert(a, (ox, oy, avail_w, half_h));
            }
            if let Some(&b) = vis.get(1) {
                rects.insert(b, (ox, oy + half_h + GAP, avail_w, half_h));
            }
        }
        "1+3" => {
            let main_w = (avail_w - GAP) * (2.0 / 3.0);
            let side_w = avail_w - GAP - main_w;
            let third_h = (avail_h - GAP * 2.0) / 3.0;
            if let Some(&a) = vis.first() {
                rects.insert(a, (ox, oy, main_w, avail_h));
            }
            for (i, &id) in vis.iter().skip(1).take(3).enumerate() {
                let y = oy + (i as f64) * (third_h + GAP);
                rects.insert(id, (ox + main_w + GAP, y, side_w, third_h));
            }
        }
        _ => {
            // 2x2 grid
            let half_w = (avail_w - GAP) / 2.0;
            let half_h = (avail_h - GAP) / 2.0;
            let coords = [
                (ox, oy),
                (ox + half_w + GAP, oy),
                (ox, oy + half_h + GAP),
                (ox + half_w + GAP, oy + half_h + GAP),
            ];
            for (i, &id) in vis.iter().take(4).enumerate() {
                rects.insert(id, (coords[i].0, coords[i].1, half_w, half_h));
            }
        }
    }

    for slot_id in 1..=4u8 {
        if let Some(wv) = app.get_webview(&slot_label(slot_id)) {
            if req.overlay_open {
                // Só abriu uma janela por cima por um instante: não vale mexer na memória.
                let _ = wv.hide();
            } else if let Some(&(x, y, w, h)) = rects.get(&slot_id) {
                let _ = wv.set_position(LogicalPosition::new(x, y));
                let _ = wv.set_size(LogicalSize::new(w.max(60.0), h.max(60.0)));
                set_slot_on_screen(app, slot_id, true);
            } else {
                set_slot_on_screen(app, slot_id, false);
            }
        }
    }
}

#[tauri::command]
fn get_config(state: State<'_, Arc<SharedState>>) -> AppConfig {
    state.config.lock().unwrap().clone()
}

/// Diz à interface quais controles funcionam neste sistema.
#[tauri::command]
fn platform_features() -> platform::Features {
    platform::FEATURES
}

#[tauri::command]
fn save_config(app: AppHandle, state: State<'_, Arc<SharedState>>, config: AppConfig) -> Result<(), String> {
    persist_config(&config)?;
    let reduce = config.reduce_animations;
    let _ = app.run_on_main_thread(move || platform::set_reduce_animations(reduce));
    *state.config.lock().unwrap() = config;
    Ok(())
}

#[tauri::command]
fn get_hunts(state: State<'_, Arc<SharedState>>, slot_id: u8, trainer: String) -> HuntReport {
    let outlook = state.outlooks.lock().unwrap().get((slot_id as usize).wrapping_sub(1)).cloned().flatten();
    let history = &state.hunts.lock().unwrap().history;
    HuntReport {
        hunts: history.summary(&trainer, today()),
        outlook,
        known: history.known_areas(),
    }
}

#[tauri::command]
fn get_session() -> Session {
    load_session()
}

#[tauri::command]
fn save_session(session: Session) -> Result<(), String> {
    persist_session(&session)
}

#[tauri::command]
fn update_layout(app: AppHandle, state: State<'_, Arc<SharedState>>, req: LayoutRequest) {
    *state.layout.lock().unwrap() = req.clone();
    apply_layout_internal(&app, &req);
}

// Precisa ser `async`: no Windows, criar uma WebView em comando síncrono congela o app.
// `was_hunting`: a conta está sendo reaberta e caçava antes, então avisa se a hunt não voltar.
#[tauri::command]
async fn start_slot(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    slot_id: u8,
    was_hunting: bool,
) -> Result<(), String> {
    if !(1..=4).contains(&slot_id) {
        return Err("Slot inválido".into());
    }
    let _ops = state.webview_ops.lock().unwrap();
    let label = slot_label(slot_id);
    if app.get_webview(&label).is_some() {
        state.active_slots.lock().unwrap()[(slot_id - 1) as usize] = true;
        return Ok(());
    }

    let win = app.get_window("main").ok_or("Janela principal não encontrada")?;
    let url = account_url(slot_id)?;
    let cfg = state.config.lock().unwrap().clone();
    if needs_new_logins() {
        emit_alert(
            &app,
            &cfg,
            slot_id,
            "warn",
            "🔑 Entre de novo nas contas",
            "As contas agora dividem o mesmo jogo para gastar menos memória. Entre mais uma vez em cada uma; o login fica salvo de novo.",
        );
    }

    let builder = WebviewBuilder::new(&label, WebviewUrl::External(url))
        .data_directory(profile_dir(&label))
        .additional_browser_args(platform::browser_args())
        .on_new_window(popups::handler(app.clone(), label.clone()))
        .on_page_load(|wv, page| {
            if page.event() == PageLoadEvent::Finished {
                platform::stay_hidden(&wv);
            }
        })
        .zoom_hotkeys_enabled(true);
    let wv = win
        .add_child(
            platform::share_process(builder, open_account(&app)),
            LogicalPosition::new(GAP, TOP_BAR_H + GAP),
            LogicalSize::new(800.0, 500.0),
        )
        .map_err(|e| e.to_string())?;

    platform::keep_running_when_hidden(&wv);
    platform::on_page_process_end(&wv, move |reason| {
        diary::log(Event::new(Kind::Account, "um processo da página acabou").account(slot_id).detail(reason));
    });
    diary::log(Event::new(Kind::Account, "ligada").account(slot_id));
    state.watches.lock().unwrap()[(slot_id - 1) as usize] = Some(AccountWatch::new(Instant::now()));
    if cfg.start_muted {
        platform::set_mute(&wv, true);
    }
    state.eco.lock().unwrap()[(slot_id - 1) as usize] = cfg.low_memory_default;
    state.on_screen.lock().unwrap()[(slot_id - 1) as usize] = None;

    state.active_slots.lock().unwrap()[(slot_id - 1) as usize] = true;
    let mut watchdog = WatchdogSlot::default();
    if was_hunting {
        watchdog.expect_hunt(Instant::now());
    }
    state.watchdog.lock().unwrap()[(slot_id - 1) as usize] = watchdog;
    state.hunts.lock().unwrap().meters[(slot_id - 1) as usize] = HuntMeter::default();
    flush_log(&app);
    state.logbooks.lock().unwrap()[(slot_id - 1) as usize] = Logbook::default();
    *state.planners[(slot_id - 1) as usize].lock().unwrap() = Plan::default();
    state.outlooks.lock().unwrap()[(slot_id - 1) as usize] = None;
    {
        let vote = &mut state.votes.lock().unwrap()[(slot_id - 1) as usize];
        *vote = VoteTracker::new(vote.record.clone());
    }
    state.captures.lock().unwrap()[(slot_id - 1) as usize] = CaptureTracker::new(chrono::Utc::now().timestamp_millis());
    state.faints.lock().unwrap()[(slot_id - 1) as usize] = FaintTracker::default();

    let layout = state.layout.lock().unwrap().clone();
    apply_layout_internal(&app, &layout);
    Ok(())
}

#[tauri::command]
async fn stop_slot(app: AppHandle, state: State<'_, Arc<SharedState>>, slot_id: u8) -> Result<(), String> {
    if !(1..=4).contains(&slot_id) {
        return Err("Slot inválido".into());
    }
    let _ops = state.webview_ops.lock().unwrap();
    state.active_slots.lock().unwrap()[(slot_id - 1) as usize] = false;
    state.watchdog.lock().unwrap()[(slot_id - 1) as usize] = WatchdogSlot::default();
    state.watches.lock().unwrap()[(slot_id - 1) as usize] = None;
    diary::log(Event::new(Kind::Account, "desligada").account(slot_id));
    popups::close_orphans(&app, &slot_label(slot_id));
    if let Some(wv) = app.get_webview(&slot_label(slot_id)) {
        wv.close().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn reload_slot(app: AppHandle, slot_id: u8) -> Result<(), String> {
    diary::log(Event::new(Kind::Account, "recarregada pela pessoa").account(slot_id));
    if let Some(wv) = app.get_webview(&slot_label(slot_id)) {
        wv.reload().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Volta ao começo do jogo na mesma conta. Sem o número no endereço, o jogo abriria outro login.
#[tauri::command]
fn home_slot(app: AppHandle, slot_id: u8) -> Result<(), String> {
    if let Some(wv) = app.get_webview(&slot_label(slot_id)) {
        wv.navigate(account_url(slot_id)?).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn set_slot_mute(app: AppHandle, slot_id: u8, muted: bool) {
    if let Some(wv) = app.get_webview(&slot_label(slot_id)) {
        platform::set_mute(&wv, muted);
    }
}

#[tauri::command]
fn set_slot_zoom(app: AppHandle, slot_id: u8, zoom: f64) -> Result<(), String> {
    if let Some(wv) = app.get_webview(&slot_label(slot_id)) {
        wv.set_zoom(zoom.clamp(0.5, 1.5)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn set_slot_eco(app: AppHandle, state: State<'_, Arc<SharedState>>, slot_id: u8, low_memory: bool) {
    if app.get_webview(&slot_label(slot_id)).is_none() {
        return;
    }
    state.eco.lock().unwrap()[(slot_id - 1) as usize] = low_memory;
    apply_memory_level(&app);
}

// Precisa ser `async` pelo mesmo motivo de `start_slot`.
#[tauri::command]
async fn open_lives(
    app: AppHandle,
    state: State<'_, Arc<SharedState>>,
    url: String,
    muted: bool,
) -> Result<(), String> {
    let parsed = Url::parse(&url).map_err(|e| e.to_string())?;
    let _ops = state.webview_ops.lock().unwrap();
    if let Some(wv) = app.get_webview("lives") {
        wv.navigate(parsed).map_err(|e| e.to_string())?;
        platform::set_mute(&wv, muted);
        return Ok(());
    }
    let win = app.get_window("main").ok_or("Janela principal não encontrada")?;
    let wv = win
        .add_child(
            WebviewBuilder::new("lives", WebviewUrl::External(parsed))
                .data_directory(profile_dir("lives"))
                .additional_browser_args(platform::browser_args())
                .on_new_window(popups::handler(app.clone(), "lives".into())),
            LogicalPosition::new(800.0, TOP_BAR_H + LIVES_CHROME_H),
            LogicalSize::new(DRAWER_W, 500.0),
        )
        .map_err(|e| e.to_string())?;

    platform::set_mute(&wv, muted);
    platform::set_low_memory(&wv, true);

    let layout = state.layout.lock().unwrap().clone();
    apply_layout_internal(&app, &layout);
    Ok(())
}

#[tauri::command]
fn set_lives_mute(app: AppHandle, muted: bool) {
    if let Some(wv) = app.get_webview("lives") {
        platform::set_mute(&wv, muted);
    }
}

#[tauri::command]
fn reload_lives(app: AppHandle) -> Result<(), String> {
    if let Some(wv) = app.get_webview("lives") {
        wv.reload().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn close_lives(app: AppHandle, state: State<'_, Arc<SharedState>>) -> Result<(), String> {
    let _ops = state.webview_ops.lock().unwrap();
    if let Some(wv) = app.get_webview("lives") {
        wv.close().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn test_webhook(url: String) -> Result<(), String> {
    send_discord_webhook(
        &url,
        "✅ PokeIdle MultiDeck conectado!",
        "Os alertas de produção parada, queda de conexão, conta aberta em outro lugar e Pokemon caído estão configurados corretamente.",
        0x9333EA,
    )
    .await
}

#[tauri::command]
fn poll_now(app: AppHandle, state: State<'_, Arc<SharedState>>) {
    poll_active_slots(&app, state.inner());
    let stats = platform::read_system_stats();
    let _ = app.emit_to("shell", "system-stats", &stats);
}

/// O que muda o comportamento do app, para entender o resto do registro. Sem um "fechou" antes de outro
/// "abriu", o app caiu ou foi encerrado à força.
fn log_opening(cfg: &AppConfig) {
    let yes = |on: bool| if on { "sim" } else { "não" };
    let options = format!(
        "leitura a cada {} s, baixa memória {}, menos animações {}, recarregar travada {}, notificações {}, Discord {}",
        cfg.poll_seconds,
        yes(cfg.low_memory_default),
        yes(cfg.reduce_animations),
        yes(cfg.auto_reload_stuck),
        yes(cfg.desktop_notifications),
        yes(!cfg.discord_webhook_url.trim().is_empty()),
    );
    diary::log(Event::new(Kind::App, "abriu").detail(options));
    std::thread::spawn(|| {
        let engine = tauri::webview_version().unwrap_or_default();
        let ram = platform::read_system_stats().ram_total_gb;
        let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
        diary::log(Event::new(Kind::App, "computador").detail(format!("{}, motor web {engine}, {ram:.0} GB de RAM, {cores} núcleos", platform::system_name())));
    });
}

/// Maior intervalo entre duas leituras antes de contar como computador suspenso.
const SLEEP_SLACK: i64 = 60;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    diary::start();
    let config = load_config();
    platform::init(&config);

    let shared = Arc::new(SharedState {
        config: Mutex::new(config),
        layout: Mutex::new(LayoutRequest::default()),
        active_slots: Mutex::new([false; 4]),
        watchdog: Mutex::new([
            WatchdogSlot::default(),
            WatchdogSlot::default(),
            WatchdogSlot::default(),
            WatchdogSlot::default(),
        ]),
        hunts: Mutex::new(HuntTracker { meters: Default::default(), history: load_hunts(), unsaved: false }),
        planners: Default::default(),
        outlooks: Default::default(),
        logbooks: Mutex::default(),
        log_file: Mutex::new(()),
        watches: Mutex::default(),
        votes: Mutex::new(load_votes().map(VoteTracker::new)),
        captures: Mutex::default(),
        faints: Mutex::default(),
        quitting: Mutex::new(false),
        in_tray: Mutex::new(false),
        eco: Mutex::new([false; 4]),
        on_screen: Mutex::new([None; 4]),
        webview_ops: Mutex::new(()),
    });

    let shared_setup = shared.clone();

    tauri::Builder::default()
        // Precisa ser o primeiro plugin. Duas cópias abertas mexeriam nos mesmos logins; em vez
        // disso, abrir de novo traz a janela de volta, inclusive onde não há ícone de bandeja.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main_window(app)))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(shared)
        .invoke_handler(tauri::generate_handler![
            get_config,
            platform_features,
            save_config,
            get_hunts,
            save_log,
            report_ui_error,
            get_session,
            save_session,
            update::update_status,
            update::check_update,
            update::install_update_now,
            update::install_update_on_close,
            update_layout,
            start_slot,
            stop_slot,
            reload_slot,
            home_slot,
            set_slot_mute,
            set_slot_zoom,
            set_slot_eco,
            open_lives,
            set_lives_mute,
            reload_lives,
            close_lives,
            wiki::sync_wiki,
            wiki::reload_wiki,
            test_webhook,
            poll_now,
        ])
        .setup(move |app| {
            log_opening(&shared_setup.config.lock().unwrap());
            app.manage(update::Updates::new(app.package_info().version.to_string()));
            platform::set_reduce_animations(shared_setup.config.lock().unwrap().reduce_animations);

            let main_win = WindowBuilder::new(app, "main")
                .title("PokeIdle MultiDeck")
                .inner_size(1280.0, 760.0)
                .min_inner_size(900.0, 560.0)
                .center()
                .build()?;

            let _shell = main_win.add_child(
                WebviewBuilder::new("shell", WebviewUrl::App("index.html".into()))
                    .data_directory(profile_dir("shell"))
                    .additional_browser_args(platform::browser_args()),
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(1280.0, 760.0),
            )?;

            // Handle resize & close-to-tray
            let handle_evt = app.handle().clone();
            let state_evt = shared_setup.clone();
            main_win.on_window_event(move |event| match event {
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    let req = state_evt.layout.lock().unwrap().clone();
                    apply_layout_internal(&handle_evt, &req);
                }
                WindowEvent::CloseRequested { api, .. } => {
                    let quitting = *state_evt.quitting.lock().unwrap();
                    let min_tray = state_evt.config.lock().unwrap().minimize_to_tray;
                    if !quitting && min_tray {
                        api.prevent_close();
                        if let Some(w) = handle_evt.get_window("main") {
                            let _ = w.hide();
                        }
                        *state_evt.in_tray.lock().unwrap() = true;
                        let req = state_evt.layout.lock().unwrap().clone();
                        apply_layout_internal(&handle_evt, &req);
                    } else if !quitting {
                        api.prevent_close();
                        update::quit(&handle_evt);
                    }
                }
                _ => {}
            });

            // Build native System Tray
            let show_item = MenuItem::with_id(app, "show", "Abrir PokeIdle MultiDeck", true, None::<&str>)?;
            let mute_item = MenuItem::with_id(app, "mute_all", "Mutar todas as contas", true, None::<&str>)?;
            let unmute_item = MenuItem::with_id(app, "unmute_all", "Desmutar todas as contas", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Sair completamente", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&show_item, &mute_item, &unmute_item, &quit_item])?;

            let state_tray = shared_setup.clone();
            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("PokeIdle MultiDeck — Contas rodando em segundo plano")
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "show" => {
                        show_main_window(app);
                    }
                    "mute_all" => {
                        let _ = app.emit_to("shell", "tray-mute-all", true);
                    }
                    "unmute_all" => {
                        let _ = app.emit_to("shell", "tray-mute-all", false);
                    }
                    "quit" => {
                        *state_tray.quitting.lock().unwrap() = true;
                        update::quit(app);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        show_main_window(app);
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            tray_builder.build(app)?;

            update::start_background_checks(app.handle().clone());

            // Background Watchdog + System RAM Monitor thread
            let handle_bg = app.handle().clone();
            let state_bg = shared_setup.clone();
            let mut hunts_saved = Instant::now();
            std::thread::spawn(move || loop {
                let poll_secs = state_bg.config.lock().unwrap().poll_seconds.clamp(5, 60);
                // O relógio de parede anda com o computador suspenso; `Instant`, nem sempre.
                let before = diary::now();
                std::thread::sleep(Duration::from_secs(poll_secs));
                let paused = diary::now() - before - poll_secs as i64;
                if paused > SLEEP_SLACK {
                    diary::log(Event::new(Kind::App, "computador suspenso").secs(paused as f64));
                }

                let stats = platform::read_system_stats();
                let _ = handle_bg.emit_to("shell", "system-stats", &stats);
                diary::on_stats(&stats, state_bg.active_slots.lock().unwrap().iter().filter(|on| **on).count());

                poll_active_slots(&handle_bg, &state_bg);

                if hunts_saved.elapsed() >= SAVE_HUNTS_EVERY {
                    hunts_saved = Instant::now();
                    let mut hunts = state_bg.hunts.lock().unwrap();
                    if hunts.unsaved {
                        let saved = save_hunts(&hunts.history);
                        hunts.unsaved = saved.is_err();
                        if let Err(e) = saved {
                            diary::failure("gravar as medidas do HxH", e);
                        }
                    }
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Erro ao iniciar PokeIdle MultiDeck");
}
