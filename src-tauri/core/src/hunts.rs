//! Rendimento real de cada hunt, medido pelo que os totais da sessão aumentam entre duas leituras.
//!
//! O "/h" que o jogo mostra não serve para comparar hunts: a sessão não zera na troca, então ele
//! mistura todas as que passaram por ela.
use crate::parser::{MeterReading, Place, SlotTelemetry};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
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

/// O dia do jogo vira às 18h de Brasília (21h UTC), quando muda a tipagem mais forte.
pub fn game_day(unix_secs: i64) -> i64 {
    (unix_secs + 3 * 3600).div_euclid(86_400)
}

#[derive(Debug, Clone, PartialEq)]
struct Spot {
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

impl History {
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
        let mut totals: Vec<Record> = Vec::new();
        for r in self.records.iter().filter(|r| r.trainer == trainer && day - r.day < KEEP_DAYS) {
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
        let bonus = 1.0 + self.bonus.get(trainer).copied().unwrap_or(0.0) / 100.0;
        let mut list: Vec<HuntSummary> = totals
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

    #[test]
    fn dia_do_jogo_vira_as_18h_de_brasilia() {
        let vespera = 1_798_577_999; // 29/12/2026 20:59:59 UTC, 17:59:59 em Brasília
        assert_eq!(game_day(vespera) + 1, game_day(vespera + 1));
    }
}
