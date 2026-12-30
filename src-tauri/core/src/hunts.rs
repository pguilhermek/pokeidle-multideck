//! Rendimento real de cada hunt, medido pelo que os totais da sessão aumentam entre duas leituras.
//!
//! O "/h" que o jogo mostra não serve para comparar hunts: a sessão não zera na troca, então ele
//! mistura todas as que passaram por ela.
use crate::parser::{MeterReading, Place, SlotTelemetry};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// Sem leitura boa por mais tempo que isto, não dá para saber o que aconteceu no meio.
const MAX_GAP_SECS: f64 = 150.0;
/// Ida ao Centro que ainda conta como custo da hunt: a equipe caiu e voltou.
const MAX_AWAY_SECS: f64 = 180.0;
const KEEP_DAYS: i64 = 30;
/// Menos que isto na tela só ocuparia espaço.
const MIN_LISTED_SECS: f64 = 30.0;
const HINT_SECS: f64 = 30.0 * 60.0;
const RELIABLE_SECS: f64 = 60.0 * 60.0;
/// Diferença que a sorte explica sozinha. Com o XP/h empatado, decidem as Coins.
const TIE: f64 = 0.10;

/// O dia do jogo vira às 18h de Brasília (21h UTC), quando muda a tipagem mais forte.
pub fn game_day(unix_secs: i64) -> i64 {
    (unix_secs + 3 * 3600).div_euclid(86_400)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Spot {
    trainer: String,
    hunt: String,
    level: u32,
    pokemon: String,
}

/// Um trecho medido, pronto para somar ao histórico.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    spot: Spot,
    xp_bonus: f64,
    secs: f64,
    xp: u64,
    coins: i64,
    kills: u64,
    away: bool,
}

struct Mark {
    spot: Spot,
    reading: MeterReading,
    /// Quando os totais mudaram pela última vez.
    at: Instant,
    seen: Instant,
    away_since: Option<Instant>,
    /// Foi ao Centro e voltou desde a última vez que os totais mudaram.
    came_back: bool,
}

/// Acompanha uma conta e devolve um trecho sempre que os totais aumentam.
#[derive(Default)]
pub struct HuntMeter {
    mark: Option<Mark>,
    /// Trocas já avisadas: de onde, para onde e em que dia do jogo.
    warned: HashSet<(Spot, String, i64)>,
}

impl HuntMeter {
    pub fn on_telemetry(&mut self, t: &SlotTelemetry, now: Instant) -> Option<Sample> {
        if t.is_conflict || t.is_reconnecting || t.is_blank || t.is_login {
            self.mark = None;
            return None;
        }
        // Quadro da sessão fechado: se ele voltar logo, os totais cobrem o intervalo.
        let reading = t.meter.as_ref()?;
        let (hunt, level) = match &reading.place {
            Place::Hunt { name, level } if !t.trainer.is_empty() => (name.clone(), *level),
            Place::Center => {
                if let Some(mark) = &mut self.mark {
                    mark.away_since.get_or_insert(now);
                    mark.seen = now;
                }
                return None;
            }
            _ => {
                self.mark = None;
                return None;
            }
        };
        let spot = Spot { trainer: t.trainer.clone(), hunt, level, pokemon: reading.pokemon.clone() };
        let new_mark = Mark { spot, reading: reading.clone(), at: now, seen: now, away_since: None, came_back: false };
        let Some(mark) = &mut self.mark else {
            self.mark = Some(new_mark);
            return None;
        };

        let since = |start: Instant| now.duration_since(start).as_secs_f64();
        let away_secs = mark.away_since.take().map(|start| {
            mark.came_back = true;
            since(start)
        });
        // Depois de uma queda, quem volta a campo pode ser outro; o tempo perdido é de quem caiu.
        let same_spot = mark.spot == new_mark.spot
            || (mark.came_back && Spot { pokemon: mark.spot.pokemon.clone(), ..new_mark.spot.clone() } == mark.spot);
        let old = &mark.reading;
        let continuous = same_spot
            && old.xp_bonus == reading.xp_bonus
            && since(mark.seen) <= MAX_GAP_SECS
            && away_secs.is_none_or(|secs| secs <= MAX_AWAY_SECS)
            // Totais menores: a sessão foi zerada no jogo.
            && reading.xp >= old.xp
            && reading.kills >= old.kills;
        if !continuous {
            self.mark = Some(new_mark);
            return None;
        }
        // Sem abate ainda, o tempo segue acumulando até o próximo.
        if reading.kills == old.kills {
            mark.seen = now;
            return None;
        }
        let sample = Sample {
            spot: mark.spot.clone(),
            xp_bonus: reading.xp_bonus,
            secs: since(mark.at),
            xp: reading.xp - old.xp,
            coins: reading.coins - old.coins,
            kills: reading.kills - old.kills,
            away: mark.came_back,
        };
        self.mark = Some(new_mark);
        Some(sample)
    }

    /// O que fazer na hunt em que a conta está.
    pub fn advice(&self, history: &History, day: i64) -> Option<Advice> {
        self.mark.as_ref().map(|mark| history.advise(&mark.spot, day))
    }

    /// Recomendação que merece um aviso, uma vez por dia do jogo para cada troca.
    pub fn new_warning(&mut self, history: &History, day: i64) -> Option<Advice> {
        let spot = self.mark.as_ref()?.spot.clone();
        let advice = history.advise(&spot, day);
        let target = advice.warn_about.clone()?;
        self.warned.insert((spot, target, day)).then_some(advice)
    }
}

/// O que uma conta fez em uma hunt em um dia do jogo.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Record {
    trainer: String,
    hunt: String,
    level: u32,
    pokemon: String,
    day: i64,
    secs: f64,
    /// XP sem os bônus, para comparar hunts feitas com boosts diferentes.
    base_xp: f64,
    coins: i64,
    kills: u64,
    /// Idas ao Centro no meio da hunt.
    exits: u32,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    records: Vec<Record>,
    /// Último bônus de XP visto em cada conta.
    bonus: HashMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HuntSummary {
    pub hunt: String,
    pub level: u32,
    pub pokemon: String,
    pub secs: f64,
    /// Com o bônus de XP que a conta tem agora.
    pub xp_per_hour: f64,
    pub coins_per_hour: f64,
    pub kills_per_hour: f64,
    pub exits: u32,
    /// "measuring" | "hint" | "reliable"
    pub confidence: &'static str,
}

/// Recomendação para a pessoa. O app só mostra: quem troca de hunt é ela, no jogo.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Advice {
    /// "wait" | "alone" | "stay" | "switch" | "test"
    pub action: &'static str,
    pub title: String,
    pub reason: String,
    /// Hunt sugerida, quando a atual já foi medida o bastante hoje para valer um aviso.
    #[serde(skip)]
    warn_about: Option<String>,
}

/// Rendimento de uma hunt usado na comparação.
struct Yield {
    label: String,
    secs: f64,
    xp: f64,
    coins: f64,
    today: bool,
}

impl Yield {
    /// `self` diante de `other`, para completar "ela rende ...".
    fn versus(&self, other: &Yield) -> String {
        let name = &other.label;
        let times = self.xp / other.xp;
        if other.xp <= 0.0 && self.xp > 0.0 || times >= 3.0 {
            return format!("mais de 3 vezes o XP/h de {name}");
        }
        let more_xp = format!("{:.0}% mais XP/h que {name}", (times - 1.0) * 100.0);
        if other.xp < self.xp * (1.0 - TIE) {
            more_xp
        } else if self.beats_in_coins(other) {
            format!("XP/h parecido com o de {name} e mais Coins/h ({} contra {})", compact(self.coins), compact(other.coins))
        } else if times >= 1.01 {
            more_xp
        } else {
            format!("XP/h e Coins/h parecidos com os de {name}")
        }
    }

    fn beats_in_coins(&self, other: &Yield) -> bool {
        self.coins - other.coins > TIE * self.coins.abs().max(other.coins.abs())
    }
}

/// O mesmo formato dos números do painel: 81.20M, 498.0K.
fn compact(n: f64) -> String {
    match n.abs() {
        a if a >= 1e9 => format!("{:.2}B", n / 1e9),
        a if a >= 1e6 => format!("{:.2}M", n / 1e6),
        a if a >= 1e3 => format!("{:.1}K", n / 1e3),
        _ => format!("{n:.0}"),
    }
}

impl History {
    /// Compara a hunt atual com as outras feitas pelo mesmo Pokemon. Entre as que ficam a menos de
    /// 10% do maior XP/h, vence a de mais Coins.
    fn advise(&self, spot: &Spot, day: i64) -> Advice {
        let same_team = |r: &Record| r.trainer == spot.trainer && r.pokemon == spot.pokemon;
        let today = self.totals(|r| same_team(r) && r.day == day);
        let (mut here, mut rivals) = (None, Vec::new());
        for all in self.totals(|r| same_team(r) && day - r.day < KEEP_DAYS) {
            // O tipo do dia muda a força dos selvagens, então a medida de hoje vale mais que a média.
            let fresh = today.iter().find(|t| t.hunt == all.hunt && t.level == all.level && t.secs >= HINT_SECS);
            let r = fresh.unwrap_or(&all);
            let hours = r.secs / 3600.0;
            let y = Yield {
                label: format!("{} Nv {}", r.hunt, r.level),
                secs: r.secs,
                xp: r.base_xp / hours,
                coins: r.coins as f64 / hours,
                today: fresh.is_some(),
            };
            if r.hunt == spot.hunt && r.level == spot.level {
                here = Some(y);
            } else if y.secs >= HINT_SECS {
                rivals.push(y);
            }
        }

        let advice = |action, title, reason| Advice { action, title, reason, warn_about: None };
        let label = format!("{} Nv {}", spot.hunt, spot.level);
        let secs = here.as_ref().map_or(0.0, |h| h.secs);
        let here = match here {
            Some(h) if h.secs >= HINT_SECS => h,
            _ => {
                let minutes = ((HINT_SECS - secs) / 60.0).ceil();
                return advice("wait", format!("Medindo {label}"), format!("Faltam cerca de {minutes} min de caça para comparar com outras hunts."));
            }
        };
        let Some(runner_up) = rivals.iter().max_by(|a, b| a.xp.total_cmp(&b.xp)) else {
            let who = if spot.pokemon.is_empty() { "este Pokemon" } else { &spot.pokemon };
            return advice(
                "alone",
                "Falta outra hunt para comparar".into(),
                format!("Com {who}, só {label} tem 30 minutos medidos. A lista da Melhor hunt do jogo serve de sugestão do que testar."),
            );
        };

        let enough_xp = here.xp.max(runner_up.xp) * (1.0 - TIE);
        let best = rivals.iter().filter(|r| r.xp >= enough_xp).max_by(|a, b| a.coins.total_cmp(&b.coins));
        let best = match best {
            Some(best) if here.xp < enough_xp || best.beats_in_coins(&here) => best,
            _ => return advice("stay", format!("Fique em {label}"), format!("Ela rende {}.", here.versus(runner_up))),
        };
        let versus = best.versus(&here);
        let mut found = if best.today {
            let when = if here.today { " nas medidas de hoje" } else { "" };
            let doubt = if best.secs.min(here.secs) < RELIABLE_SECS { " Ainda é um indício, com menos de 1 hora medida." } else { "" };
            advice("switch", format!("Troque para {}", best.label), format!("Ela rendeu {versus}{when}.{doubt}"))
        } else {
            advice(
                "test",
                format!("Teste {} por 30 minutos", best.label),
                format!("Em outros dias ela rendeu {versus}, mas o tipo do dia pode mudar isso."),
            )
        };
        found.warn_about = here.today.then(|| best.label.clone());
        found
    }

    /// Soma os dias de cada hunt com cada Pokemon.
    fn totals(&self, wanted: impl Fn(&Record) -> bool) -> Vec<Record> {
        let mut totals: Vec<Record> = Vec::new();
        for r in self.records.iter().filter(|r| wanted(r)) {
            match totals.iter_mut().find(|t| t.hunt == r.hunt && t.level == r.level && t.pokemon == r.pokemon) {
                Some(t) => {
                    t.secs += r.secs;
                    t.base_xp += r.base_xp;
                    t.coins += r.coins;
                    t.kills += r.kills;
                    t.exits += r.exits;
                }
                None => totals.push(r.clone()),
            }
        }
        totals
    }

    pub fn add(&mut self, sample: Sample, day: i64) {
        let Sample { spot, xp_bonus, .. } = sample;
        self.bonus.insert(spot.trainer.clone(), xp_bonus);
        let found = self.records.iter().position(|r| {
            r.day == day && r.trainer == spot.trainer && r.hunt == spot.hunt && r.level == spot.level && r.pokemon == spot.pokemon
        });
        let index = found.unwrap_or_else(|| {
            self.records.retain(|r| day - r.day < KEEP_DAYS);
            let Spot { trainer, hunt, level, pokemon } = spot;
            self.records.push(Record { trainer, hunt, level, pokemon, day, ..Record::default() });
            self.records.len() - 1
        });
        let record = &mut self.records[index];
        record.secs += sample.secs;
        record.base_xp += sample.xp as f64 / (1.0 + xp_bonus / 100.0);
        record.coins += sample.coins;
        record.kills += sample.kills;
        record.exits += u32::from(sample.away);
    }

    /// Hunts medidas de uma conta nos últimos 30 dias, da que rende mais XP para a que rende menos.
    pub fn summary(&self, trainer: &str, day: i64) -> Vec<HuntSummary> {
        let bonus = 1.0 + self.bonus.get(trainer).copied().unwrap_or(0.0) / 100.0;
        let mut list: Vec<HuntSummary> = self
            .totals(|r| r.trainer == trainer && day - r.day < KEEP_DAYS)
            .into_iter()
            .filter(|t| t.secs >= MIN_LISTED_SECS)
            .map(|t| {
                let hours = t.secs / 3600.0;
                HuntSummary {
                    xp_per_hour: t.base_xp * bonus / hours,
                    coins_per_hour: t.coins as f64 / hours,
                    kills_per_hour: t.kills as f64 / hours,
                    confidence: match t.secs {
                        s if s < HINT_SECS => "measuring",
                        s if s < RELIABLE_SECS => "hint",
                        _ => "reliable",
                    },
                    hunt: t.hunt,
                    level: t.level,
                    pokemon: t.pokemon,
                    secs: t.secs,
                    exits: t.exits,
                }
            })
            .collect();
        list.sort_by(|a, b| b.xp_per_hour.total_cmp(&a.xp_per_hour));
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_hud_snapshot;
    use std::time::Duration;

    const DAY: i64 = 20_000;

    /// Uma conta de mentira: cada passo diz o que a tela mostra e quantos segundos depois.
    struct Conta {
        meter: HuntMeter,
        history: History,
        now: Instant,
        lugar: String,
        pokemon: &'static str,
        bonus: &'static str,
        xp: u64,
        coins: i64,
        kills: u64,
        aviso: &'static str,
    }

    impl Conta {
        fn em(lugar: &str) -> Self {
            Conta {
                meter: HuntMeter::default(),
                history: History::default(),
                now: Instant::now(),
                lugar: lugar.into(),
                pokemon: "Tyranitar",
                bonus: "+100%",
                xp: 0,
                coins: 0,
                kills: 0,
                aviso: "",
            }
        }

        fn le(&mut self, segundos: u64) {
            self.now += Duration::from_secs(segundos);
            let texto = format!(
                "conta\nNv 407\nEQUIPE\n{} Nv 350\npoder 12.345\nMODO ECONOMIA\n{}\nSESSÃO\nXP\n{}\n1:00\nXP TREINADOR\n{}\n1/h\n\
                 LUCRO LÍQUIDO\n{}\n1/h\nABATES\n{}\n1/h\n{}\n",
                self.pokemon, self.lugar, self.bonus, self.xp, self.coins, self.kills, self.aviso
            );
            let t = parse_hud_snapshot(1, "", &texto);
            if let Some(sample) = self.meter.on_telemetry(&t, self.now) {
                self.history.add(sample, DAY);
            }
        }

        /// Caça por `minutos`, com um abate por leitura de 10 segundos.
        fn caca(&mut self, minutos: u64, xp: u64, coins: i64) {
            for _ in 0..minutos * 6 {
                self.xp += xp;
                self.coins += coins;
                self.kills += 1;
                self.le(10);
            }
        }

        fn resumo(&self) -> Vec<HuntSummary> {
            self.history.summary("conta", DAY)
        }
    }

    #[test]
    fn cada_hunt_tem_a_sua_medida_na_mesma_sessao() {
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        c.caca(40, 1_000, 10);
        c.lugar = "Pupitar · nível 300".into();
        c.caca(70, 500, 50);
        let r = c.resumo();
        assert_eq!(r.iter().map(|h| (h.hunt.as_str(), h.level)).collect::<Vec<_>>(), [("Larvitar", 290), ("Pupitar", 300)]);
        assert_eq!((r[0].xp_per_hour.round(), r[0].coins_per_hour.round()), (360_000.0, 3_600.0));
        assert_eq!((r[1].xp_per_hour.round(), r[1].coins_per_hour.round()), (180_000.0, 18_000.0));
        assert_eq!((r[0].confidence, r[1].confidence), ("hint", "reliable"));
    }

    #[test]
    fn boost_de_xp_nao_favorece_uma_hunt() {
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        c.caca(10, 1_000, 0);
        // O dobro de bônus paga o dobro por abate, mas a hunt não ficou melhor.
        c.lugar = "Pupitar · nível 300".into();
        c.bonus = "+300%";
        c.caca(10, 2_000, 0);
        let r = c.resumo();
        assert_eq!(r[0].xp_per_hour.round(), r[1].xp_per_hour.round());
        assert_eq!(r[0].xp_per_hour.round(), 720_000.0, "mostra o rendimento com o bônus de agora");
    }

    #[test]
    fn queda_curta_conta_como_custo_da_hunt() {
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        c.caca(10, 1_000, 0);
        c.lugar = "Centro Pokemon · Cerulean".into();
        for _ in 0..6 {
            c.le(10);
        }
        c.lugar = "Larvitar · nível 290".into();
        c.pokemon = "Gengar"; // quem voltou a campo foi outro
        c.le(10);
        c.pokemon = "Tyranitar";
        for _ in 0..12 {
            c.le(10); // demora para achar o próximo selvagem
        }
        c.xp += 1_000;
        c.kills += 1;
        c.le(10);
        let r = c.resumo();
        assert_eq!((r.len(), r[0].exits, r[0].secs), (1, 1, 800.0));
    }

    #[test]
    fn ida_demorada_ao_centro_nao_conta() {
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        c.caca(10, 1_000, 0);
        c.lugar = "Centro Pokemon · Cerulean".into();
        for _ in 0..60 {
            c.le(10);
        }
        c.lugar = "Larvitar · nível 290".into();
        c.le(10);
        c.caca(1, 1_000, 0);
        let r = c.resumo();
        assert_eq!((r[0].exits, r[0].secs), (0, 660.0));
    }

    #[test]
    fn xp_de_boss_nao_entra_na_hunt() {
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        c.caca(10, 1_000, 0);
        c.lugar = "Arena · Mewtwo · Nv 500".into();
        c.le(10);
        c.xp += 9_000_000;
        c.lugar = "Larvitar · nível 290".into();
        c.le(10);
        c.caca(1, 1_000, 0);
        assert_eq!(c.resumo()[0].xp_per_hour.round(), 360_000.0);
    }

    #[test]
    fn sessao_zerada_queda_de_conexao_e_silencio_recomecam_a_medida() {
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        c.caca(2, 1_000, 0);
        (c.xp, c.kills) = (0, 0);
        c.le(10);
        c.caca(2, 1_000, 0);
        c.aviso = "Sem conexão";
        c.le(10);
        c.aviso = "";
        c.xp += 5_000_000;
        c.kills += 9;
        c.le(10);
        c.caca(2, 1_000, 0);
        c.xp += 5_000_000;
        c.kills += 9;
        c.le(3_600);
        let r = c.resumo();
        assert_eq!((r[0].secs, r[0].xp_per_hour.round()), (360.0, 360_000.0));
    }

    #[test]
    fn hunt_sem_abates_paga_o_tempo_parado() {
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        for _ in 0..29 {
            c.le(10);
        }
        c.xp += 1_000;
        c.kills += 1;
        c.le(10);
        assert_eq!((c.resumo()[0].secs, c.resumo()[0].kills_per_hour), (300.0, 12.0));
    }

    #[test]
    fn historico_sobrevive_ao_arquivo_e_esquece_depois_de_30_dias() {
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        c.caca(5, 1_000, -20);
        let salvo = serde_json::to_string(&c.history).unwrap();
        let mut lido: History = serde_json::from_str(&salvo).unwrap();
        assert_eq!(lido.summary("conta", DAY), c.resumo());
        assert_eq!(lido.summary("conta", DAY)[0].coins_per_hour.round(), -7_200.0);
        assert!(lido.summary("outra", DAY).is_empty());
        assert!(lido.summary("conta", DAY + KEEP_DAYS).is_empty());

        let sample = Sample {
            spot: Spot { trainer: "conta".into(), hunt: "Nova".into(), level: 1, pokemon: String::new() },
            xp_bonus: 0.0, secs: 1.0, xp: 1, coins: 0, kills: 1, away: false,
        };
        lido.add(sample, DAY + KEEP_DAYS);
        assert_eq!(lido.records.len(), 1, "o arquivo não cresce para sempre");
    }

    /// Histórico de "conta" com Tyranitar: hunt, dia, minutos, XP/h e Coins/h.
    fn historico(medidas: &[(&str, i64, f64, f64, i64)]) -> History {
        let mut h = History::default();
        for &(hunt, dia, minutos, xp, coins) in medidas {
            let horas = minutos / 60.0;
            h.records.push(Record {
                trainer: "conta".into(), hunt: hunt.into(), level: 300, pokemon: "Tyranitar".into(), day: dia,
                secs: minutos * 60.0, base_xp: xp * horas, coins: (coins as f64 * horas) as i64, kills: 1, exits: 0,
            });
        }
        h
    }

    fn spot(hunt: &str) -> Spot {
        Spot { trainer: "conta".into(), hunt: hunt.into(), level: 300, pokemon: "Tyranitar".into() }
    }

    fn conselho(medidas: &[(&str, i64, f64, f64, i64)], aqui: &str) -> (&'static str, String, String) {
        let a = historico(medidas).advise(&spot(aqui), DAY);
        (a.action, a.title, a.reason)
    }

    #[test]
    fn mais_xp_vence_mesmo_com_menos_coins() {
        let medidas = [("A", DAY, 60.0, 80e6, 900_000), ("B", DAY, 60.0, 100e6, 100_000)];
        assert_eq!(conselho(&medidas, "A"), ("switch", "Troque para B Nv 300".into(), "Ela rendeu 25% mais XP/h que A Nv 300 nas medidas de hoje.".into()));
        assert_eq!(conselho(&medidas, "B"), ("stay", "Fique em B Nv 300".into(), "Ela rende 25% mais XP/h que A Nv 300.".into()));
    }

    #[test]
    fn coins_decidem_quando_o_xp_difere_menos_de_10_por_cento() {
        let medidas = [("A", DAY, 60.0, 100e6, 498_000), ("B", DAY, 60.0, 95e6, 812_000)];
        let (acao, titulo, motivo) = conselho(&medidas, "A");
        assert_eq!((acao, titulo.as_str()), ("switch", "Troque para B Nv 300"));
        assert_eq!(motivo, "Ela rendeu XP/h parecido com o de A Nv 300 e mais Coins/h (812.0K contra 498.0K) nas medidas de hoje.");
        assert_eq!(conselho(&medidas, "B").0, "stay");
        // Um pouco além de 10%, as Coins não contam mais.
        assert_eq!(conselho(&[("A", DAY, 60.0, 100e6, 0), ("B", DAY, 60.0, 89e6, 812_000)], "A").0, "stay");
        // Prejuízo menor também é mais Coins.
        assert_eq!(conselho(&[("A", DAY, 60.0, 100e6, -90_000), ("B", DAY, 60.0, 95e6, -20_000)], "A").0, "switch");
    }

    #[test]
    fn empate_em_tudo_nao_pede_troca() {
        let medidas = [("A", DAY, 60.0, 95e6, 500_000), ("B", DAY, 60.0, 100e6, 520_000)];
        assert_eq!(conselho(&medidas, "A"), ("stay", "Fique em A Nv 300".into(), "Ela rende XP/h e Coins/h parecidos com os de B Nv 300.".into()));
        assert_eq!(conselho(&medidas, "B").0, "stay");
    }

    #[test]
    fn seguir_a_recomendacao_nunca_da_voltas() {
        // Cada vizinha empata em XP e paga mais Coins; seguir de par em par giraria para sempre.
        let medidas = [("A", DAY, 60.0, 100e6, 100_000), ("B", DAY, 60.0, 92e6, 300_000), ("C", DAY, 60.0, 85e6, 900_000)];
        assert_eq!(conselho(&medidas, "A").1, "Troque para B Nv 300");
        assert_eq!(conselho(&medidas, "C").1, "Troque para B Nv 300");
        assert_eq!(conselho(&medidas, "B").0, "stay");
    }

    #[test]
    fn sem_meia_hora_de_medida_nao_ha_recomendacao() {
        let (acao, _, motivo) = conselho(&[("A", DAY, 12.0, 80e6, 0), ("B", DAY, 60.0, 900e6, 0)], "A");
        assert_eq!((acao, motivo.as_str()), ("wait", "Faltam cerca de 18 min de caça para comparar com outras hunts."));
        assert_eq!(conselho(&[], "Nova").0, "wait");
        assert_eq!(conselho(&[("A", DAY, 60.0, 80e6, 0), ("B", DAY, 29.0, 900e6, 0)], "A").0, "alone");
        let mut outro = historico(&[("A", DAY, 60.0, 80e6, 0), ("B", DAY, 60.0, 900e6, 0)]);
        outro.records[1].pokemon = "Gengar".into();
        assert_eq!(outro.advise(&spot("A"), DAY).action, "alone", "só compara o mesmo Pokemon em campo");
    }

    #[test]
    fn medida_de_outro_dia_vira_teste_e_a_de_hoje_vale_mais() {
        // Ontem B foi ótima, mas o tipo do dia mudou.
        let ontem = ("B", DAY - 1, 300.0, 100e6, 0);
        let (acao, titulo, _) = conselho(&[("A", DAY, 60.0, 80e6, 0), ontem], "A");
        assert_eq!((acao, titulo.as_str()), ("test", "Teste B Nv 300 por 30 minutos"));
        // Depois do teste, vale o que ela rendeu hoje.
        let testada = [("A", DAY, 60.0, 80e6, 0), ontem, ("B", DAY, 30.0, 40e6, 0)];
        assert_eq!(conselho(&testada, "B").1, "Troque para A Nv 300");
        assert_eq!(conselho(&testada, "A").0, "stay");
    }

    #[test]
    fn avisa_uma_vez_por_dia_e_so_com_a_hunt_atual_medida_hoje() {
        let mut c = Conta::em("A · nível 300");
        c.le(0);
        let mut h = historico(&[("A", DAY, 40.0, 80e6, 0), ("B", DAY, 60.0, 100e6, 0)]);
        assert_eq!(c.meter.new_warning(&h, DAY).unwrap().title, "Troque para B Nv 300");
        assert_eq!(c.meter.new_warning(&h, DAY), None);
        // No dia seguinte ainda não há medida nova: mostra no painel, sem avisar.
        assert_eq!(c.meter.new_warning(&h, DAY + 1), None);
        assert_eq!(c.meter.advice(&h, DAY + 1).unwrap().action, "test");
        h.records.extend(historico(&[("A", DAY + 1, 30.0, 80e6, 0)]).records);
        assert_eq!(c.meter.new_warning(&h, DAY + 1).unwrap().action, "test");
    }

    #[test]
    fn dia_do_jogo_vira_as_18h_de_brasilia() {
        let vespera = 1_798_577_999; // 29/12/2026 20:59:59 UTC, 17:59:59 em Brasília
        assert_eq!(game_day(vespera) + 1, game_day(vespera + 1));
    }
}
