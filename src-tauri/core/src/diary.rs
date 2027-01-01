//! Registro do aplicativo: o que falhou, o que aconteceu com cada conta e quanto o app gastou.
//!
//! Serve para achar defeitos depois de horas de uso. Só guarda números e textos do próprio app: nick, chat,
//! links e senhas ficam de fora, e toda mensagem de erro passa por [`clean`] antes de ser gravada.
use crate::logbook::text;
use crate::parser::{Page, Place, SlotTelemetry};
use regex::{Captures, Regex};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// A mesma falha, seguida, vira uma linha só neste intervalo, com a quantidade.
const REPEAT_EVERY: Duration = Duration::from_secs(300);
/// Um dado pode sumir por um instante, como ao trocar de Pokemon.
const MISSING_AFTER: Duration = Duration::from_secs(300);
const MAX_TEXT: usize = 200;

const COLUMNS: [&str; 14] = [
    // `inicio` só existe no que tem duração: é quando os `segundos` começaram a contar.
    "quando", "inicio", "versao", "conta", "tipo", "o_que", "detalhe", "segundos", "vezes",
    "ram_app_mb", "ram_maior_processo_mb", "ram_livre_gb", "cpu_app_pct", "leitura_mais_lenta_ms",
];

pub fn header() -> String {
    COLUMNS.join(";")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Abriu, fechou, ficou parado com o computador.
    App,
    /// Memória e processador, de tempos em tempos.
    Usage,
    Account,
    /// Um aviso mostrado à pessoa.
    Alert,
    Failure,
    /// Um dado que a página deixou de mostrar.
    Reading,
    Vote,
    Popup,
    Update,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::App => "app",
            Kind::Usage => "consumo",
            Kind::Account => "conta",
            Kind::Alert => "aviso",
            Kind::Failure => "falha",
            Kind::Reading => "leitura",
            Kind::Vote => "votacao",
            Kind::Popup => "popup",
            Kind::Update => "atualizacao",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub kind: Kind,
    pub account: Option<u8>,
    pub what: String,
    pub detail: String,
    pub secs: Option<f64>,
}

/// Quanto o app gastava na hora do evento.
#[derive(Debug, Clone, Default)]
pub struct Usage {
    pub app_mb: f64,
    /// Com as contas dividindo um processo, é o delas.
    pub biggest_mb: f64,
    pub free_gb: f64,
    pub cpu_pct: Option<f64>,
    pub slowest_ms: Option<u64>,
}

impl Event {
    pub fn new(kind: Kind, what: impl Into<String>) -> Self {
        Event { kind, account: None, what: what.into(), detail: String::new(), secs: None }
    }

    pub fn account(self, slot_id: u8) -> Self {
        Event { account: Some(slot_id), ..self }
    }

    pub fn detail(self, detail: impl ToString) -> Self {
        Event { detail: detail.to_string(), ..self }
    }

    pub fn secs(self, secs: f64) -> Self {
        Event { secs: Some(secs), ..self }
    }

    /// `at`: a hora do evento, em segundos desde 1970. `when` a escreve no horário da pessoa.
    pub fn row(&self, at: i64, when: impl Fn(i64) -> String, version: &str, times: u32, usage: &Usage) -> String {
        let whole = |n: f64| if n > 0.0 { format!("{n:.0}") } else { String::new() };
        let decimal = |n: f64| format!("{n:.1}").replace('.', ",");
        [
            when(at),
            self.secs.map_or(String::new(), |s| when(at - s.round() as i64)),
            version.to_string(),
            self.account.map_or(String::new(), |a| a.to_string()),
            self.kind.label().to_string(),
            text(&clean(&self.what)),
            text(&clean(&self.detail)),
            self.secs.map_or(String::new(), |s| format!("{s:.0}")),
            times.to_string(),
            whole(usage.app_mb),
            whole(usage.biggest_mb),
            if usage.free_gb > 0.0 { decimal(usage.free_gb) } else { String::new() },
            usage.cpu_pct.map_or(String::new(), decimal),
            usage.slowest_ms.map_or(String::new(), |ms| ms.to_string()),
        ]
        .join(";")
    }
}

/// O título de um aviso sem o "(nome da conta)" do fim.
pub fn alert_title(title: &str) -> &str {
    title.split(" (").next().unwrap_or(title)
}

/// Tira de uma mensagem o que pode identificar a pessoa ou dar acesso à conta dela: links, e-mails, pastas
/// do usuário, códigos e tudo o que estiver entre aspas, que costuma ser conteúdo e não explicação.
pub fn clean(message: &str) -> String {
    static RULES: OnceLock<[(Regex, &str); 7]> = OnceLock::new();
    let rules = RULES.get_or_init(|| {
        [
            (r#""[^"]*("|$)"#, "[texto]"),
            (r"(?i)\b[a-z][a-z0-9+.-]*://\S+|\bwww\.\S+", "[link]"),
            (r"\S+@\S+", "[email]"),
            (r"(?i)(\b[a-z]:\\|/(home|users|root|tmp|var|run|mnt|media)/)\S*", "[pasta]"),
            (r"(?i)\b(token|senha|password|secret|sess\w*|auth\w*|cookie)\b\s*[=:]\s*(bearer\s+)?\S+", "$1=[oculto]"),
            // Só com "=", para manter "status code: 500".
            (r"(?i)\b(code|key)=\S+", "$1=[oculto]"),
            (r"[A-Za-z0-9_.%+/=-]{24,}", ""),
        ]
        .map(|(pattern, to)| (Regex::new(pattern).unwrap(), to))
    });
    let (long, plain) = rules.split_last().unwrap();
    let mut out = message.to_string();
    for (re, to) in plain {
        out = re.replace_all(&out, *to).into_owned();
    }
    // Um código tem números; um nome comprido de função, não.
    out = long.0.replace_all(&out, |c: &Captures| if c[0].contains(|x: char| x.is_ascii_digit()) { "[oculto]".to_string() } else { c[0].to_string() }).into_owned();
    out.chars().take(MAX_TEXT).collect()
}

/// Junta as falhas repetidas, para um erro a cada leitura não encher o arquivo.
#[derive(Default)]
pub struct Repeats {
    seen: HashMap<Event, (Instant, u32)>,
}

impl Eq for Event {}

// Duas falhas são a mesma pelo lugar e pelo texto.
impl std::hash::Hash for Event {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        (self.kind, self.account, &self.what, &self.detail).hash(h);
    }
}

impl Repeats {
    /// Quantas vezes gravar na linha, ou `None` para só contar.
    pub fn on_event(&mut self, event: &Event, now: Instant) -> Option<u32> {
        if event.kind != Kind::Failure {
            return Some(1);
        }
        if let Some((_, held)) = self.seen.get_mut(event) {
            *held += 1;
            return None;
        }
        self.seen.insert(event.clone(), (now, 0));
        Some(1)
    }

    /// As repetições que já esperaram o bastante, ou todas ao fechar o arquivo.
    pub fn due(&mut self, now: Instant, all: bool) -> Vec<(Event, u32)> {
        let mut due = Vec::new();
        self.seen.retain(|event, (at, held)| {
            if !all && now.duration_since(*at) < REPEAT_EVERY {
                return true;
            }
            if *held == 0 {
                return all;
            }
            due.push((event.clone(), *held));
            (*at, *held) = (now, 0);
            true
        });
        due
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Condition {
    Opening,
    InGame,
    Login,
    Reconnecting,
    Blank,
    Conflict,
    /// A página não responde à leitura.
    Silent,
}

impl Condition {
    pub fn of(t: &SlotTelemetry) -> Self {
        match t {
            t if t.is_conflict => Condition::Conflict,
            t if t.is_reconnecting => Condition::Reconnecting,
            t if t.is_login => Condition::Login,
            t if t.is_blank => Condition::Blank,
            _ => Condition::InGame,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Condition::Opening => "abrindo",
            Condition::InGame => "no jogo",
            Condition::Login => "na tela de login",
            Condition::Reconnecting => "reconectando",
            Condition::Blank => "tela vazia",
            Condition::Conflict => "aberta em outro lugar",
            Condition::Silent => "sem responder",
        }
    }
}

/// Acompanha uma conta aberta: em que situação ela está, há quanto tempo, e o que a página não mostra mais.
pub struct AccountWatch {
    condition: Condition,
    since: Instant,
    missing: HashMap<&'static str, (Instant, bool)>,
}

impl AccountWatch {
    pub fn new(now: Instant) -> Self {
        AccountWatch { condition: Condition::Opening, since: now, missing: HashMap::new() }
    }

    /// Um evento quando a situação muda. Os segundos são o quanto durou a anterior.
    pub fn on_condition(&mut self, condition: Condition, now: Instant) -> Option<Event> {
        if condition == self.condition {
            return None;
        }
        let event = Event::new(Kind::Account, condition.label())
            .detail(format!("antes: {}", self.condition.label()))
            .secs(now.duration_since(self.since).as_secs_f64());
        (self.condition, self.since) = (condition, now);
        self.missing.clear();
        Some(event)
    }

    /// Avisa uma vez quando um dado que o app usa some da página, e quando ele volta.
    pub fn on_page(&mut self, t: &SlotTelemetry, page: &Page, now: Instant) -> Vec<Event> {
        if Condition::of(t) != Condition::InGame {
            return Vec::new();
        }
        let on_hunt = matches!(t.place, Place::Hunt { .. });
        let fields = [
            ("nome do treinador", t.trainer.is_empty()),
            ("nível do treinador", t.level.is_empty()),
            ("barra de XP do treinador", t.trainer_progress.is_none()),
            ("lugar", page.place.trim().is_empty()),
            ("cartão do Pokemon", t.active.card.is_none()),
            ("HP do Pokemon", t.hp.is_none()),
            ("XP do nível do Pokemon", t.level_xp.is_none()),
            ("bônus de XP", t.xp_bonus.is_none()),
            ("tipo do dia", on_hunt && t.day_type.is_none()),
        ];
        let mut events = Vec::new();
        for (name, gone) in fields {
            if !gone {
                if let Some((since, true)) = self.missing.remove(name) {
                    events.push(Event::new(Kind::Reading, "dado voltou").detail(name).secs(now.duration_since(since).as_secs_f64()));
                }
                continue;
            }
            let (since, told) = self.missing.entry(name).or_insert((now, false));
            if !*told && now.duration_since(*since) >= MISSING_AFTER {
                *told = true;
                events.push(Event::new(Kind::Reading, "dado sumiu da página").detail(name));
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_page;

    #[test]
    fn mensagem_de_erro_sai_sem_dados_da_pessoa() {
        for (suja, limpa) in [
            ("error sending request for url (https://discord.com/api/webhooks/123/AbC-dEf)", "error sending request for url ([link]"),
            ("falhou em C:\\Users\\Fulano\\AppData\\x.json: acesso negado", "falhou em [pasta] acesso negado"),
            ("não abriu /home/fulano/.local/share/x.json", "não abriu [pasta]"),
            ("token=abc123 e code=99, status code: 500", "token=[oculto] e code=[oculto] status code: 500"),
            ("Authorization: Bearer abc", "Authorization=[oculto]"),
            ("Unexpected token 'x', \"treinador_teste\" is not valid", "Unexpected token 'x', [texto] is not valid"),
            ("aspas abertas \"nick", "aspas abertas [texto]"),
            ("conta fulano@exemplo.com recusada", "conta [email] recusada"),
            ("sessão eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9 inválida", "sessão [oculto] inválida"),
            ("Cannot read properties of null (reading 'textContent')", "Cannot read properties of null (reading 'textContent')"),
        ] {
            assert_eq!(clean(suja), limpa);
        }
        assert_eq!(clean(&"é ".repeat(500)).chars().count(), MAX_TEXT);
        assert_eq!(alert_title("🔴 Página travada (nick (dois))"), "🔴 Página travada");
    }

    #[test]
    fn linha_tem_todas_as_colunas() {
        let usage = Usage { app_mb: 1234.4, biggest_mb: 900.0, free_gb: 3.21, cpu_pct: Some(12.34), slowest_ms: Some(40) };
        let e = Event::new(Kind::Failure, "abrir; conta").account(2).detail("=1\n+1").secs(61.7);
        assert_eq!(e.row(1000, |s| s.to_string(), "0.1.7", 3, &usage), "1000;938;0.1.7;2;falha;abrir conta;1+1;62;3;1234;900;3,2;12,3;40");
        assert_eq!(e.row(0, |_| String::new(), "", 1, &Usage::default()).matches(';').count(), COLUMNS.len() - 1);
    }

    #[test]
    fn falha_repetida_vira_uma_linha_com_a_quantidade() {
        let (mut r, t) = (Repeats::default(), Instant::now());
        let at = |s| t + Duration::from_secs(s);
        let e = Event::new(Kind::Failure, "gravar hunts").detail("disco cheio");
        assert_eq!(r.on_event(&e, t), Some(1));
        assert_eq!(r.on_event(&e, at(30)), None);
        assert_eq!(r.on_event(&e, at(60)), None);
        assert_eq!(r.on_event(&e.clone().account(1), at(60)), Some(1));
        assert!(r.due(at(100), false).is_empty());
        assert_eq!(r.due(at(300), false), [(e.clone(), 2)]);
        // Parou de acontecer: a próxima volta a ser gravada na hora.
        assert!(r.due(at(600), false).is_empty());
        assert_eq!(r.on_event(&e, at(700)), Some(1));
        assert_eq!(r.on_event(&e, at(701)), None);
        assert_eq!(r.due(at(702), true), [(e.clone(), 1)]);
        assert_eq!(r.on_event(&e, at(703)), None);
        // O que não é falha sempre tem linha própria.
        let conta = Event::new(Kind::Account, "no jogo");
        assert_eq!((r.on_event(&conta, t), r.on_event(&conta, t)), (Some(1), Some(1)));
    }

    #[test]
    fn mede_quanto_a_conta_ficou_em_cada_situacao() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let mut w = AccountWatch::new(t);
        let e = w.on_condition(Condition::InGame, at(12)).unwrap();
        assert_eq!((e.what.as_str(), e.detail.as_str(), e.secs), ("no jogo", "antes: abrindo", Some(12.0)));
        assert!(w.on_condition(Condition::InGame, at(20)).is_none());
        w.on_condition(Condition::Silent, at(100)).unwrap();
        let e = w.on_condition(Condition::InGame, at(175)).unwrap();
        assert_eq!((e.detail.as_str(), e.secs), ("antes: sem responder", Some(75.0)));
    }

    #[test]
    fn dado_que_some_da_pagina_e_avisado_uma_vez() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let mut w = AccountWatch::new(t);
        let body = "XP TREINADOR 1.000 2.000/h\n".repeat(5);
        let page = |bonus: &str| Page { body: body.clone(), trainer: "nick".into(), trainer_level: "10".into(), bonus: bonus.into(), ..Default::default() };
        let mut read = |bonus: &str, s| {
            let p = page(bonus);
            let telemetry = parse_page(1, &p);
            assert_eq!(Condition::of(&telemetry), Condition::InGame);
            w.on_page(&telemetry, &p, at(s)).into_iter().filter(|e| e.detail == "bônus de XP").map(|e| (e.what, e.secs)).collect::<Vec<_>>()
        };
        assert!(read("", 0).is_empty());
        assert_eq!(read("", 300), [("dado sumiu da página".to_string(), None)]);
        assert!(read("", 310).is_empty());
        assert_eq!(read("XP+10%", 400), [("dado voltou".to_string(), Some(400.0))]);
        assert!(read("XP+10%", 410).is_empty());
    }
}
