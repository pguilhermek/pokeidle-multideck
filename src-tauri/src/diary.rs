//! Registro do aplicativo, em um arquivo na pasta de dados. O app não envia nada.
//!
//! Qualquer parte do app pode chamar [`log`]: quem grava é uma thread só disto, então a janela e a leitura
//! das contas nunca esperam o disco.
use crate::config::app_log;
use crate::platform::SystemStats;
use pokeidle_core::diary::{header, Event, Kind, Repeats, Usage};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const USAGE_EVERY: Duration = Duration::from_secs(300);
/// A primeira linha de consumo sai antes, para servir de ponto de partida.
const FIRST_USAGE: Duration = Duration::from_secs(60);
const FLUSH_TIMEOUT: Duration = Duration::from_secs(2);

enum Message {
    Event(Event, i64, Usage),
    Flush(Sender<()>),
}

static QUEUE: OnceLock<Sender<Message>> = OnceLock::new();
static METER: Mutex<Option<Meter>> = Mutex::new(None);

/// Última medida de memória, e o que juntou desde a última linha de consumo.
struct Meter {
    usage: Usage,
    since: Instant,
    every: Duration,
    cpu_secs: f64,
    last_cpu_total: f64,
    slowest_ms: Option<u64>,
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn local_time(secs: i64) -> String {
    let time = chrono::DateTime::from_timestamp(secs, 0).unwrap_or_default();
    time.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Toda linha dos dois registros começa com o fuso e o sistema; a data e a hora vêm nas colunas de cada um.
pub fn stamped_header(header: &str) -> String {
    format!("fuso;sistema;{header}")
}

pub fn stamped(row: &str) -> String {
    format!("UTC{};{};{row}", chrono::Local::now().format("%:z"), std::env::consts::OS)
}

/// Chamar antes de tudo, para pegar também as falhas da abertura.
pub fn start() {
    let (tx, rx) = channel();
    if QUEUE.set(tx).is_err() {
        return;
    }
    std::thread::spawn(move || {
        let mut repeats = Repeats::default();
        let write = |event: &Event, secs: i64, times: u32, usage: &Usage| {
            let row = event.row(secs, local_time, env!("CARGO_PKG_VERSION"), times, usage);
            if let Err(e) = app_log().append(&stamped_header(&header()), &stamped(&row)) {
                eprintln!("Registro do aplicativo: {e}");
            }
        };
        loop {
            let message = rx.recv_timeout(USAGE_EVERY);
            let flushing = matches!(message, Ok(Message::Flush(_)));
            if let Ok(Message::Event(event, secs, usage)) = &message {
                if let Some(times) = repeats.on_event(event, Instant::now()) {
                    write(event, *secs, times, usage);
                }
            }
            for (event, times) in repeats.due(Instant::now(), flushing) {
                write(&event, now(), times, &Usage::default());
            }
            match message {
                Ok(Message::Flush(done)) => drop(done.send(())),
                Err(RecvTimeoutError::Disconnected) => return,
                _ => {}
            }
        }
    });

    let show = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let why = payload.downcast_ref::<&str>().copied().or_else(|| payload.downcast_ref::<String>().map(String::as_str)).unwrap_or_default();
        let place = info.location().map(|l| format!("{}:{}", l.file().rsplit(['/', '\\']).next().unwrap_or_default(), l.line())).unwrap_or_default();
        failure("o app quebrou", format!("{place} {why}"));
        // O app pode fechar logo em seguida.
        flush();
        show(info);
    }));
}

pub fn log(event: Event) {
    // `try_lock`: uma quebra com a medida em uso não pode travar aqui.
    let usage = METER.try_lock().ok().and_then(|m| m.as_ref().map(|m| m.usage.clone())).unwrap_or_default();
    send(event, usage);
}

fn send(event: Event, usage: Usage) {
    if let Some(queue) = QUEUE.get() {
        let _ = queue.send(Message::Event(event, now(), usage));
    }
}

/// `what` é fixo; `why` pode vir do sistema e é limpo antes de gravar.
pub fn failure(what: &str, why: impl ToString) {
    let why = why.to_string();
    eprintln!("{what}: {why}");
    log(Event::new(Kind::Failure, what).detail(why));
}

/// Espera tudo o que foi pedido até agora chegar ao disco.
pub fn flush() {
    let (tx, rx) = channel();
    if QUEUE.get().is_some_and(|q| q.send(Message::Flush(tx)).is_ok()) {
        let _ = rx.recv_timeout(FLUSH_TIMEOUT);
    }
}

/// Recebe cada medida de memória e grava uma linha de consumo a cada 5 minutos.
pub fn on_stats(stats: &SystemStats, open_accounts: usize) {
    let mut guard = METER.lock().unwrap();
    let meter = guard.get_or_insert_with(|| Meter {
        usage: Usage::default(),
        since: Instant::now(),
        every: FIRST_USAGE,
        cpu_secs: 0.0,
        last_cpu_total: stats.app_cpu_secs,
        slowest_ms: None,
    });
    meter.usage = Usage { app_mb: stats.app_ram_mb, biggest_mb: stats.biggest_process_mb, free_gb: stats.ram_free_gb, ..Usage::default() };
    // Um processo que fechou leva o tempo dele junto: ali não dá para saber quanto gastou.
    meter.cpu_secs += (stats.app_cpu_secs - meter.last_cpu_total).max(0.0);
    meter.last_cpu_total = stats.app_cpu_secs;
    let secs = meter.since.elapsed().as_secs_f64();
    if secs < meter.every.as_secs_f64() {
        return;
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    let usage = Usage { cpu_pct: Some(meter.cpu_secs / secs / cores * 100.0), slowest_ms: meter.slowest_ms.take(), ..meter.usage.clone() };
    (meter.since, meter.every, meter.cpu_secs) = (Instant::now(), USAGE_EVERY, 0.0);
    send(Event::new(Kind::Usage, "consumo").detail(format!("{open_accounts} contas abertas")).secs(secs), usage);
}

/// Quanto uma conta demorou para responder à leitura. Mostra se o jogo está engasgando.
pub fn on_answer(took: Duration) {
    if let Some(meter) = METER.lock().unwrap().as_mut() {
        meter.slowest_ms = meter.slowest_ms.max(Some(took.as_millis() as u64));
    }
}
