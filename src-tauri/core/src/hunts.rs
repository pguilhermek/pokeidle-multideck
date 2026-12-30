//! HxH: quanto cada hunt rende e qual vale mais a pena.
//!
//! A hunt atual é medida pelo que os totais da sessão aumentam entre duas leituras. O "/h" que o jogo
//! mostra não serve: a sessão não zera na troca, então ele mistura todas as hunts que passaram por ela.
//! As outras são calculadas pela força do Pokemon, sem precisar ir até elas.
use crate::forecast::{coins_per_kill, is_shielded, species, unnamed, xp_per_kill, Fighter, Ground, Species, Toll, Type};
use crate::parser::{ActivePokemon, Area, MeterReading, Place, SlotTelemetry};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

/// Sem leitura boa por mais tempo que isto, não dá para saber o que aconteceu no meio.
const MAX_GAP_SECS: f64 = 150.0;
/// Ida ao Centro que ainda conta como custo da hunt: a equipe caiu e voltou.
const MAX_AWAY_SECS: f64 = 180.0;
const KEEP_DAYS: i64 = 30;
/// Menos que isto na tela só ocuparia espaço.
const MIN_LISTED_SECS: f64 = 30.0;
/// Abates de uma horda cheia.
const HORDE: u64 = 16;
/// Hordas que uma hunt precisa para a medida dela valer.
const READY_HORDES: u32 = 3;
/// Quanto o ritmo costuma variar de uma horda para outra. Vale por 3 hordas quando há poucas medidas.
const USUAL_SPREAD: f64 = 0.10;
/// Erro do cálculo feito com o cartão do Pokemon. Em 7 hunts medidas em contas de verdade, ele errou 4% em
/// média e 9% no pior caso.
const CARD_MARGIN: f64 = 0.10;
/// Diferença entre o cartão e a medida que mostra que o cartão não conta tudo, como um golpe ensinado por TM.
const CARD_TRUST: f64 = 0.15;
/// Erro do cálculo feito com a força que uma medida mostra, além do erro da própria medida. Diante da
/// previsão do próprio jogo, a pior de 6 espécies errou 18%.
const CALC_MARGIN: f64 = 0.15;
/// Diferença de XP/h que não justifica trocar. Abaixo dela, decidem as Coins.
const TIE: f64 = 0.10;
/// Neste ritmo quase todo selvagem cai no primeiro golpe, porque o limite a pé é perto de 980 por hora.
/// A medida mostra só a força mínima do Pokemon, e o cálculo das hunts difíceis sai baixo demais.
const EASY_KILLS: f64 = 850.0;
/// Hunts calculadas que aparecem no painel.
const LISTED_CALCULATED: usize = 5;
/// A partir deste pedaço do HP em um golpe só, vale avisar que a outra hunt machuca.
const HARD_HIT: f64 = 0.15;
/// Gasto por HP que o Pokemon perde. As poções do Market curam perto de 1 HP por Coin.
const COINS_PER_HP: f64 = 1.0;
/// Outros gastos por abate, quase todos com pokebolas, quando ainda não há medida. Em 5 hunts de contas de
/// verdade, foram de 80 a 120.
const USUAL_EXPENSES: f64 = 100.0;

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
    trainer_level: u32,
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
        let spot = Spot { trainer: t.trainer.clone(), hunt, level, pokemon: reading.active.name.clone() };
        let trainer_level = t.level.parse().unwrap_or(0);
        let new_mark = Mark { spot, trainer_level, reading: reading.clone(), at: now, seen: now, away_since: None, came_back: false };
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

    /// O que fazer na hunt em que a conta está, e as melhores entre as que ela ainda não fez.
    pub fn outlook(&self, history: &History, day: i64) -> Option<Outlook> {
        self.mark.as_ref().map(|mark| history.outlook(&mark.spot, mark.trainer_level, &mark.reading.active, day))
    }

    /// Recomendação que merece um aviso, uma vez por dia do jogo para cada troca.
    pub fn new_warning(&mut self, history: &History, day: i64) -> Option<Advice> {
        let advice = self.outlook(history, day)?.advice;
        let target = advice.warn_about.clone()?;
        let spot = self.mark.as_ref()?.spot.clone();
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
    /// Hordas medidas, com a soma e a soma dos quadrados dos segundos por abate de cada uma.
    hordes: u32,
    pace: f64,
    pace_squared: f64,
    /// Horda que ainda não fechou.
    open_secs: f64,
    open_kills: u64,
}

impl Record {
    fn ready(&self) -> bool {
        self.hordes >= READY_HORDES
    }

    fn per_hour(&self, total: f64) -> f64 {
        total * 3600.0 / self.secs
    }

    /// Margem de erro do ritmo medido, com 90% de confiança.
    fn margin(&self) -> f64 {
        let n = f64::from(self.hordes.max(1));
        let mean = self.pace / n;
        let spread = if mean > 0.0 { (self.pace_squared - n * mean * mean).max(0.0) / (mean * mean) } else { 0.0 };
        let variance = (3.0 * USUAL_SPREAD.powi(2) + spread) / (3.0 + n - 1.0);
        1.65 * (variance / n).sqrt()
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    records: Vec<Record>,
    /// Último bônus de XP visto em cada conta.
    bonus: HashMap<String, f64>,
    /// Hunts conhecidas, pelo nome. Os níveis só aparecem dentro do jogo.
    areas: BTreeMap<String, Area>,
    /// Tipagem de cada dia do jogo.
    day_types: BTreeMap<i64, Type>,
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
    /// "measuring" | "measured" | "calculated"
    pub source: &'static str,
    /// Margem de erro, em %.
    pub margin: f64,
}

/// O que o painel mostra para a hunt em que a conta está.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Outlook {
    pub advice: Advice,
    pub calculated: Vec<HuntSummary>,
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

#[derive(Debug, Clone, Copy, PartialEq)]
enum Source {
    Today,
    Calculated,
    /// Medida em outro dia, quando não dá para calcular o de hoje.
    Past,
}

/// Rendimento de uma hunt usado na comparação.
#[derive(Clone)]
struct Yield {
    hunt: String,
    level: u32,
    /// Sem bônus.
    xp: f64,
    coins: f64,
    kills: f64,
    margin: f64,
    source: Source,
    /// Maior golpe que o Pokemon pode levar lá, em partes do HP cheio dele.
    worst_hit: f64,
    exits: u32,
}

impl Yield {
    fn label(&self) -> String {
        format!("{} Nv {}", self.hunt, self.level)
    }

    /// XP/h que ainda vale a troca depois de descontar a margem de erro. Descontar aqui, e só do lado da
    /// candidata, faz seguir as recomendações nunca dar voltas.
    fn safe_xp(&self) -> f64 {
        // Entre duas hunts medidas, erram as duas.
        let margin = if self.source == Source::Calculated { self.margin } else { self.margin * std::f64::consts::SQRT_2 };
        self.xp * (1.0 - margin.max(TIE)) / (1.0 - TIE)
    }

    /// `self` diante de `other`, para completar "ela rende ...".
    fn versus(&self, other: &Yield) -> String {
        let name = other.label();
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

struct Yields {
    here: Option<Yield>,
    others: Vec<Yield>,
    /// O Pokemon só foi medido em hunts fáceis demais para mostrar a força dele.
    only_easy: bool,
}

/// Todas as Outlands têm os mesmos Pokemon, no mesmo nível: "Dragonite · Outland 2" é Dragonite.
fn area_name(hunt: &str) -> &str {
    hunt.split(" · ").next().unwrap_or(hunt)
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
    /// Guarda as hunts lidas no Mapa. Devolve se havia novidade.
    pub fn learn_areas(&mut self, areas: Vec<Area>) -> bool {
        let mut news = false;
        for area in areas {
            if species(&area.name).is_some() && self.areas.get(&area.name) != Some(&area) {
                self.areas.insert(area.name.clone(), area);
                news = true;
            }
        }
        news
    }

    /// Guarda a tipagem do dia. Devolve se era novidade.
    pub fn learn_day_type(&mut self, day: i64, day_type: Type) -> bool {
        self.day_types.retain(|d, _| day - d < KEEP_DAYS);
        self.day_types.insert(day, day_type) != Some(day_type)
    }

    pub fn known_areas(&self) -> usize {
        self.areas.len()
    }

    /// Selvagens de uma hunt. Vazio quando o app não conhece o Pokemon.
    fn wild(&self, hunt: &str) -> Vec<&'static Species> {
        let name = area_name(hunt);
        let others = self.areas.get(name).map(|a| a.others.as_slice()).unwrap_or_default();
        let Some(main) = species(name) else { return Vec::new() };
        std::iter::once(main).chain(others.iter().filter_map(|o| species(o))).collect()
    }

    /// Rendimento da hunt atual e das outras que a conta pode fazer com o mesmo Pokemon. A medida de hoje
    /// vale mais que o cálculo, e o cálculo mais que a medida de outro dia, porque a tipagem do dia muda.
    fn yields(&self, spot: &Spot, trainer_level: u32, active: &ActivePokemon, day: i64) -> Yields {
        let same_team = |r: &Record| r.trainer == spot.trainer && r.pokemon == spot.pokemon && day - r.day < KEEP_DAYS;
        let is_here = |hunt: &str, level: u32| hunt == spot.hunt && level == spot.level;
        let shielded = is_shielded(trainer_level);
        let ground = |hunt: &str, level: u32, day: i64| {
            Ground { wild: self.wild(hunt), level, day_type: self.day_types.get(&day).copied(), shielded }
        };

        let named = species(&spot.pokemon);
        let me = named.cloned().or_else(|| unnamed(&active.types));
        // Com apelido, os atributos da espécie são um chute, e o cartão não ajuda.
        let card = active.card.filter(|_| named.is_some() && active.level > 0);
        let by_card = me.as_ref().zip(card).map(|(me, card)| Fighter::from_card(me, active.level, card));

        // A medida que melhor mostra a força do Pokemon: a da hunt atual, ou a mais recente dele em outra.
        // As fáceis demais ficam por último. Ao lado do cartão, que é de agora, só vale a de hoje.
        let easy = |r: &Record| r.per_hour(r.kills as f64) >= EASY_KILLS;
        let measure = self
            .records
            .iter()
            .filter(|r| same_team(r) && r.ready() && (by_card.is_none() || r.day == day))
            .max_by_key(|r| (!easy(r), r.day == day && is_here(&r.hunt, r.level), r.day, r.hordes));
        let by_measure = measure.zip(me.as_ref()).and_then(|(r, me)| {
            let kills = r.per_hour(r.kills as f64);
            let ground = ground(&r.hunt, r.level, r.day);
            // Perto do ritmo máximo, a medida só mostra uma força mínima.
            let ratio = by_card.as_ref().map(|f| kills / f.kills_per_hour(&ground));
            let agrees = ratio.is_some_and(|ratio| (ratio - 1.0).abs() <= CARD_TRUST + r.margin() || easy(r) && ratio < 1.0);
            let fighter = if agrees { None } else { Fighter::from_measure(me, active.level, &ground, kills) };
            fighter.map(|f| (f, CALC_MARGIN.hypot(r.margin())))
        });
        let only_easy = by_card.is_none() && measure.is_some_and(easy);
        let fighter = by_measure.or(by_card.map(|f| (f, CARD_MARGIN)));

        let toll = |hunt: &str, level: u32, day: i64, kills: f64| {
            fighter.as_ref().map(|(f, _)| f.toll(&ground(hunt, level, day), kills)).unwrap_or_default()
        };
        let usual_cost = |toll: &Toll| USUAL_EXPENSES + toll.hp_per_kill * COINS_PER_HP;
        // Em cada hunt medida hoje, o gasto usual por abate e quantas vezes ele a pessoa gastou de verdade.
        let costs: Vec<(f64, f64)> = self
            .records
            .iter()
            .filter(|r| same_team(r) && r.ready() && r.day == day)
            .map(|r| {
                let kills = r.kills as f64;
                let usual = usual_cost(&toll(&r.hunt, r.level, day, r.per_hour(kills)));
                (usual, (coins_per_kill(r.level) - r.coins as f64 / kills).max(0.0) / usual)
            })
            .collect();
        let cost = |toll: &Toll| {
            let usual = usual_cost(toll);
            let unlike = |c: &(f64, f64)| (c.0 / usual).ln().abs();
            usual * costs.iter().min_by(|a, b| unlike(a).total_cmp(&unlike(b))).map_or(1.0, |c| c.1)
        };

        let measured = |r: &Record, source: Source| {
            let kills = r.per_hour(r.kills as f64);
            Yield {
                hunt: r.hunt.clone(),
                level: r.level,
                xp: r.per_hour(r.base_xp),
                coins: r.per_hour(r.coins as f64),
                kills,
                margin: r.margin(),
                source,
                worst_hit: toll(&r.hunt, r.level, day, kills).worst_hit,
                exits: r.exits,
            }
        };
        let calculated = |hunt: &str, level: u32| {
            let (fighter, margin) = fighter.as_ref()?;
            let ground = ground(hunt, level, day);
            let kills = fighter.kills_per_hour(&ground);
            let toll = fighter.toll(&ground, kills);
            let survives = is_here(hunt, level) || !toll.is_deadly();
            (kills > 0.0 && survives).then(|| Yield {
                hunt: hunt.to_string(),
                level,
                xp: kills * xp_per_kill(level),
                coins: kills * (coins_per_kill(level) - cost(&toll)),
                kills,
                margin: *margin,
                source: Source::Calculated,
                worst_hit: toll.worst_hit,
                exits: 0,
            })
        };

        let today = self.totals(|r| same_team(r) && r.day == day && r.ready());
        let past = self.totals(|r| same_team(r) && r.ready());
        let best_known = |hunt: &str, level: u32| {
            let find = |list: &[Record]| list.iter().find(|r| r.hunt == hunt && r.level == level).cloned();
            find(&today)
                .map(|r| measured(&r, Source::Today))
                .or_else(|| calculated(hunt, level))
                .or_else(|| find(&past).map(|r| measured(&r, Source::Past)))
        };

        let mut candidates: Vec<(&str, u32)> = past.iter().map(|r| (r.hunt.as_str(), r.level)).collect();
        // Se o jogo mudou o nível de uma hunt, a medida antiga não vale mais.
        candidates.retain(|(hunt, level)| self.areas.get(area_name(hunt)).is_none_or(|a| a.level == *level));
        for area in self.areas.values().filter(|a| a.level <= trainer_level) {
            if !candidates.iter().any(|(hunt, _)| area_name(hunt) == area.name) {
                candidates.push((&area.name, area.level));
            }
        }
        candidates.retain(|(hunt, _)| area_name(hunt) != area_name(&spot.hunt));
        let others = candidates.into_iter().filter_map(|(hunt, level)| best_known(hunt, level)).collect();
        Yields { here: best_known(&spot.hunt, spot.level), others, only_easy }
    }

    fn outlook(&self, spot: &Spot, trainer_level: u32, active: &ActivePokemon, day: i64) -> Outlook {
        let yields = self.yields(spot, trainer_level, active, day);
        let bonus = self.bonus_factor(&spot.trainer);
        let mut calculated: Vec<&Yield> = yields.others.iter().chain(&yields.here).filter(|y| y.source == Source::Calculated).collect();
        calculated.sort_by(|a, b| b.xp.total_cmp(&a.xp));
        let calculated = calculated.into_iter().take(LISTED_CALCULATED).map(|y| HuntSummary {
            hunt: y.hunt.clone(),
            level: y.level,
            pokemon: spot.pokemon.clone(),
            secs: 0.0,
            xp_per_hour: y.xp * bonus,
            coins_per_hour: y.coins,
            kills_per_hour: y.kills,
            exits: 0,
            source: "calculated",
            margin: y.margin * 100.0,
        }).collect();
        Outlook { calculated, advice: self.advise(spot, yields, day) }
    }

    /// Vence a hunt de mais XP/h. Entre as que ficam a menos de 10% dela, vence a de mais Coins.
    fn advise(&self, spot: &Spot, yields: Yields, day: i64) -> Advice {
        let Yields { here, others: mut rivals, only_easy } = yields;
        let advice = |action, title, reason| Advice { action, title, reason, warn_about: None };
        let Some(here) = here else {
            return advice("wait", format!("Medindo {} Nv {}", spot.hunt, spot.level), self.missing_hordes(spot, day));
        };
        let label = here.label();
        // Quem já está caindo aqui não deve ir para onde batem mais forte.
        let falling = here.source == Source::Today && here.exits >= 2;
        if falling {
            rivals.retain(|r| r.source == Source::Today || r.worst_hit <= 1.2 * here.worst_hit);
        }
        let only_easy = only_easy && !falling;
        let too_easy = || {
            advice(
                "alone",
                "Hunt fácil demais para comparar".into(),
                format!("Aqui os selvagens caem quase no ritmo máximo, e isso não mostra a força do seu Pokemon. Com {READY_HORDES} hordas em uma hunt de nível mais alto, o app calcula as outras."),
            )
        };
        let Some(runner_up) = rivals.iter().max_by(|a, b| a.safe_xp().total_cmp(&b.safe_xp())) else {
            if only_easy && self.areas.len() > 1 {
                return too_easy();
            }
            return advice(
                "alone",
                "Falta conhecer outras hunts".into(),
                "Abra o Mapa do jogo em modo Lista, uma vez em cada região. O app lê o nível das hunts e calcula quanto cada uma rende.".into(),
            );
        };

        let enough_xp = here.xp.max(runner_up.safe_xp()) * (1.0 - TIE);
        let needs_xp = here.xp < enough_xp;
        let best = rivals
            .iter()
            .filter(|r| if needs_xp { r.safe_xp() >= enough_xp } else { r.xp >= enough_xp && r.beats_in_coins(&here) })
            .max_by(|a, b| a.coins.total_cmp(&b.coins));
        // Sem a tipagem do dia, o cálculo pode errar feio nas hunts desse tipo.
        let no_day_type = if self.day_types.contains_key(&day) {
            ""
        } else {
            " Falta a tipagem do dia, que o app lê com o Modo Economia ligado."
        };
        let Some(best) = best else {
            if only_easy && runner_up.source == Source::Calculated {
                return too_easy();
            }
            let calculated = [here.source, runner_up.source].contains(&Source::Calculated);
            let (start, note) = if calculated { ("Pelo cálculo, ela", no_day_type) } else { ("Ela", "") };
            let reason = if runner_up.xp * (1.0 - TIE) > here.xp {
                format!("{} pode render um pouco mais, mas a diferença cabe na margem de erro.{note}", runner_up.label())
            } else {
                format!("{start} rende {}.{note}", here.versus(runner_up))
            };
            return advice("stay", format!("Fique em {label}"), reason);
        };

        let versus = best.versus(&here);
        let mut found = match best.source {
            Source::Today => {
                let when = if here.source == Source::Today { " nas medidas de hoje" } else { "" };
                advice("switch", format!("Troque para {}", best.label()), format!("Ela rendeu {versus}{when}."))
            }
            Source::Calculated => {
                let danger = if best.worst_hit >= HARD_HIT {
                    let share = best.worst_hit * 100.0;
                    format!(" Um golpe de lá pode tirar {share:.0}% do HP do seu Pokemon, então cuidado com quedas.")
                } else {
                    String::new()
                };
                advice(
                    "test",
                    format!("Teste {}", best.label()),
                    format!("Pelo cálculo, ela deve render {versus}. {READY_HORDES} hordas lá confirmam.{danger}{no_day_type}"),
                )
            }
            Source::Past => advice(
                "test",
                format!("Teste {}", best.label()),
                format!("Em outros dias ela rendeu {versus}, mas a tipagem do dia pode mudar isso."),
            ),
        };
        if here.source == Source::Today {
            found.warn_about = match best.source {
                // As primeiras calculadas ficam muito perto uma da outra: um aviso por dia basta para todas.
                Source::Calculated => needs_xp.then(String::new),
                _ => Some(best.label()),
            };
        }
        found
    }

    fn missing_hordes(&self, spot: &Spot, day: i64) -> String {
        let record = self.records.iter().find(|r| {
            r.day == day && r.trainer == spot.trainer && r.hunt == spot.hunt && r.level == spot.level && r.pokemon == spot.pokemon
        });
        let hordes = READY_HORDES.saturating_sub(record.map_or(0, |r| r.hordes)).max(1);
        let time = record.filter(|r| r.kills > 0).map(|r| {
            let kills = (u64::from(hordes) * HORDE).saturating_sub(r.open_kills).max(1);
            format!(" (cerca de {:.0} min)", (kills as f64 * r.secs / r.kills as f64 / 60.0).ceil())
        });
        let (verb, noun) = if hordes == 1 { ("Falta", "horda") } else { ("Faltam", "hordas") };
        format!("{verb} {hordes} {noun}{} para calcular quanto as outras hunts rendem.", time.unwrap_or_default())
    }

    fn bonus_factor(&self, trainer: &str) -> f64 {
        1.0 + self.bonus.get(trainer).copied().unwrap_or(0.0) / 100.0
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
                    t.hordes += r.hordes;
                    t.pace += r.pace;
                    t.pace_squared += r.pace_squared;
                }
                None => totals.push(r.clone()),
            }
        }
        totals
    }

    pub fn add(&mut self, sample: Sample, day: i64) {
        let Sample { spot, xp_bonus, .. } = sample;
        let name = area_name(&spot.hunt).to_string();
        let others = self.areas.get(&name).map(|a| a.others.clone()).unwrap_or_default();
        self.learn_areas(vec![Area { name, level: spot.level, others }]);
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
        record.open_secs += sample.secs;
        record.open_kills += sample.kills;
        if record.open_kills >= HORDE {
            let pace = record.open_secs / record.open_kills as f64;
            record.hordes += 1;
            record.pace += pace;
            record.pace_squared += pace * pace;
            (record.open_secs, record.open_kills) = (0.0, 0);
        }
    }

    /// Hunts medidas de uma conta nos últimos 30 dias, da que rende mais XP para a que rende menos.
    pub fn summary(&self, trainer: &str, day: i64) -> Vec<HuntSummary> {
        let bonus = self.bonus_factor(trainer);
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
                    source: if t.ready() { "measured" } else { "measuring" },
                    margin: t.margin() * 100.0,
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
    use crate::forecast::Card;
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
        assert_eq!((r[0].source, r[1].source), ("measured", "measured"));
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
    fn tres_hordas_bastam_e_a_margem_diminui() {
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        let mut margens = Vec::new();
        for hordas in 1..=20 {
            for _ in 0..HORDE {
                c.xp += 1_000;
                c.kills += 1;
                // Ora demora mais, ora menos.
                c.le(if hordas % 2 == 0 { 6 } else { 7 });
            }
            let h = &c.resumo()[0];
            assert_eq!(h.source, if hordas < 3 { "measuring" } else { "measured" });
            margens.push(h.margin);
        }
        assert!(margens[2] < 11.0 && margens[19] < 4.0, "{margens:?}");

        // Ritmo irregular dá mais margem.
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        for horda in 0..6 {
            for _ in 0..HORDE {
                c.xp += 1_000;
                c.kills += 1;
                c.le(if horda % 2 == 0 { 3 } else { 12 });
            }
        }
        assert!(c.resumo()[0].margin > 2.0 * margens[5], "{}", c.resumo()[0].margin);
    }

    /// Uma hunt medida: hunt, dia, hordas, XP/h e Coins/h. O nível é sempre 300.
    type Medida<'a> = (&'a str, i64, u32, f64, i64);

    fn registro(&(hunt, dia, hordas, xp, coins): &Medida, level: u32, kills_h: f64) -> Record {
        let kills = u64::from(hordas) * HORDE;
        let horas = kills as f64 / kills_h;
        let pace = 3600.0 / kills_h;
        let variation = 1.0 + USUAL_SPREAD.powi(2) * f64::from(hordas.saturating_sub(1)) / f64::from(hordas);
        Record {
            trainer: "conta".into(), hunt: hunt.into(), level, pokemon: "Tyranitar".into(), day: dia,
            secs: horas * 3600.0, base_xp: xp * horas, coins: (coins as f64 * horas) as i64, kills, exits: 0,
            hordes: hordas, pace: pace * f64::from(hordas), pace_squared: pace * pace * f64::from(hordas) * variation,
            open_secs: 0.0, open_kills: 0,
        }
    }

    /// Histórico de "conta" com Tyranitar, em hunts que o app não sabe calcular.
    fn historico(medidas: &[Medida]) -> History {
        History { records: medidas.iter().map(|m| registro(m, 300, 500.0)).collect(), ..History::default() }
    }

    fn spot(hunt: &str) -> Spot {
        Spot { trainer: "conta".into(), hunt: hunt.into(), level: 300, pokemon: "Tyranitar".into() }
    }

    fn eu(card: Option<Card>) -> ActivePokemon {
        ActivePokemon { level: 350, card, ..ActivePokemon::default() }
    }

    fn conselho(medidas: &[Medida], aqui: &str) -> (&'static str, String, String) {
        let a = historico(medidas).outlook(&spot(aqui), 407, &eu(None), DAY).advice;
        (a.action, a.title, a.reason)
    }

    #[test]
    fn mais_xp_vence_mesmo_com_menos_coins() {
        let medidas = [("A", DAY, 30, 80e6, 900_000), ("B", DAY, 30, 100e6, 100_000)];
        assert_eq!(conselho(&medidas, "A"), ("switch", "Troque para B Nv 300".into(), "Ela rendeu 25% mais XP/h que A Nv 300 nas medidas de hoje.".into()));
        assert_eq!(conselho(&medidas, "B"), ("stay", "Fique em B Nv 300".into(), "Ela rende 25% mais XP/h que A Nv 300.".into()));
    }

    #[test]
    fn coins_decidem_quando_o_xp_difere_menos_de_10_por_cento() {
        let medidas = [("A", DAY, 30, 100e6, 498_000), ("B", DAY, 30, 95e6, 812_000)];
        let (acao, titulo, motivo) = conselho(&medidas, "A");
        assert_eq!((acao, titulo.as_str()), ("switch", "Troque para B Nv 300"));
        assert_eq!(motivo, "Ela rendeu XP/h parecido com o de A Nv 300 e mais Coins/h (812.0K contra 498.0K) nas medidas de hoje.");
        assert_eq!(conselho(&medidas, "B").0, "stay");
        // Um pouco além de 10%, as Coins não contam mais.
        assert_eq!(conselho(&[("A", DAY, 30, 100e6, 0), ("B", DAY, 30, 89e6, 812_000)], "A").0, "stay");
        // Prejuízo menor também é mais Coins.
        assert_eq!(conselho(&[("A", DAY, 30, 100e6, -90_000), ("B", DAY, 30, 95e6, -20_000)], "A").0, "switch");
    }

    #[test]
    fn empate_em_tudo_nao_pede_troca() {
        let medidas = [("A", DAY, 30, 95e6, 500_000), ("B", DAY, 30, 100e6, 520_000)];
        assert_eq!(conselho(&medidas, "A"), ("stay", "Fique em A Nv 300".into(), "Ela rende XP/h e Coins/h parecidos com os de B Nv 300.".into()));
        assert_eq!(conselho(&medidas, "B").0, "stay");
    }

    #[test]
    fn com_poucas_hordas_a_diferenca_precisa_passar_da_margem() {
        let medidas = |hordas| [("A", DAY, hordas, 100e6, 0), ("B", DAY, hordas, 113e6, 0)];
        let (acao, _, motivo) = conselho(&medidas(3), "A");
        assert_eq!((acao, motivo.as_str()), ("stay", "B Nv 300 pode render um pouco mais, mas a diferença cabe na margem de erro."));
        assert_eq!(conselho(&medidas(30), "A").0, "switch");
        assert_eq!(conselho(&[("A", DAY, 3, 100e6, 0), ("B", DAY, 3, 130e6, 0)], "A").0, "switch", "diferença grande aparece logo");
    }

    #[test]
    fn seguir_a_recomendacao_nunca_da_voltas() {
        // Cada vizinha empata em XP e paga mais Coins; seguir de par em par giraria para sempre.
        let medidas = [("A", DAY, 30, 100e6, 100_000), ("B", DAY, 30, 92e6, 300_000), ("C", DAY, 30, 85e6, 900_000)];
        assert_eq!(conselho(&medidas, "A").1, "Troque para B Nv 300");
        assert_eq!(conselho(&medidas, "C").1, "Troque para B Nv 300");
        assert_eq!(conselho(&medidas, "B").0, "stay");

        // O mesmo com rendimentos e quantidades de hordas variados.
        let mut semente = 7_u64;
        let mut sorteia = |ate: u64| {
            semente = semente.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (semente >> 33) % ate
        };
        let nomes = ["A", "B", "C", "D", "E", "F"];
        for _ in 0..500 {
            let medidas = nomes.map(|n| (n, DAY, 3 + sorteia(20) as u32, 70e6 + sorteia(60) as f64 * 1e6, sorteia(900) as i64 * 1_000));
            let mut aqui = "A".to_string();
            let passos = (0..10).take_while(|_| match conselho(&medidas, &aqui) {
                ("switch", titulo, _) => {
                    aqui = titulo.trim_start_matches("Troque para ").trim_end_matches(" Nv 300").to_string();
                    true
                }
                _ => false,
            });
            assert!(passos.count() < nomes.len(), "{medidas:?}");
        }
    }

    #[test]
    fn sem_tres_hordas_ainda_nao_ha_recomendacao() {
        let (acao, _, motivo) = conselho(&[("A", DAY, 1, 80e6, 0)], "A");
        assert_eq!((acao, motivo.as_str()), ("wait", "Faltam 2 hordas (cerca de 4 min) para calcular quanto as outras hunts rendem."));
        assert_eq!(conselho(&[], "Nova").2, "Faltam 3 hordas para calcular quanto as outras hunts rendem.");
        assert_eq!(conselho(&[("A", DAY, 5, 80e6, 0), ("B", DAY, 2, 900e6, 0)], "A").0, "alone");
        let mut outro = historico(&[("A", DAY, 5, 80e6, 0), ("B", DAY, 5, 900e6, 0)]);
        outro.records[1].pokemon = "Gengar".into();
        assert_eq!(outro.outlook(&spot("A"), 407, &eu(None), DAY).advice.action, "alone", "só compara o mesmo Pokemon em campo");
    }

    #[test]
    fn medida_de_outro_dia_vira_teste_e_a_de_hoje_vale_mais() {
        // Ontem B foi ótima, mas a tipagem do dia mudou.
        let ontem = ("B", DAY - 1, 90, 100e6, 0);
        let (acao, titulo, _) = conselho(&[("A", DAY, 30, 80e6, 0), ontem], "A");
        assert_eq!((acao, titulo.as_str()), ("test", "Teste B Nv 300"));
        // Depois do teste, vale o que ela rendeu hoje.
        let testada = [("A", DAY, 30, 80e6, 0), ontem, ("B", DAY, 4, 40e6, 0)];
        assert_eq!(conselho(&testada, "B").1, "Troque para A Nv 300");
        assert_eq!(conselho(&testada, "A").0, "stay");
    }

    #[test]
    fn avisa_uma_vez_por_dia_e_so_com_a_hunt_atual_medida_hoje() {
        let mut c = Conta::em("A · nível 300");
        c.le(0);
        let mut h = historico(&[("A", DAY, 30, 80e6, 0), ("B", DAY, 30, 100e6, 0)]);
        assert_eq!(c.meter.new_warning(&h, DAY).unwrap().title, "Troque para B Nv 300");
        assert_eq!(c.meter.new_warning(&h, DAY), None);
        // No dia seguinte ainda não há medida nova: mostra no painel, sem avisar.
        assert_eq!(c.meter.new_warning(&h, DAY + 1), None);
        assert_eq!(c.meter.outlook(&h, DAY + 1).unwrap().advice.action, "test");
        h.records.extend(historico(&[("A", DAY + 1, 5, 80e6, 0)]).records);
        assert_eq!(c.meter.new_warning(&h, DAY + 1).unwrap().action, "test");
    }

    const PEDRA: Type = 12;

    /// Tyranitar medido em Ancient Pupitar Nv 150 no ritmo que o jogo previu para uma conta de verdade.
    fn com_mapa(kills_h: f64) -> (History, Spot) {
        let mut h = History::default();
        h.records.push(registro(&("Ancient Pupitar", DAY, 5, kills_h * xp_per_kill(150), 879_000), 150, kills_h));
        let area = |name: &str, level| Area { name: name.into(), level, others: Vec::new() };
        assert!(h.learn_areas(vec![area("Ancient Pupitar", 150), area("Larvitar", 290), area("Tyranitar", 900), area("Caterpie", 20)]));
        (h, Spot { trainer: "conta".into(), hunt: "Ancient Pupitar".into(), level: 150, pokemon: "Tyranitar".into() })
    }

    #[test]
    fn calcula_hunts_onde_a_conta_nunca_foi() {
        let (mut h, spot) = com_mapa(1_058.0);
        h.learn_day_type(DAY, 0);
        h.bonus.insert("conta".into(), 348.3);
        let o = h.outlook(&spot, 407, &eu(None), DAY);
        // O nível de Tyranitar Nv 900 ainda está bloqueado para a conta.
        assert_eq!(o.calculated.iter().map(|c| c.hunt.as_str()).collect::<Vec<_>>(), ["Larvitar", "Caterpie"]);
        // O jogo previu 105M de XP/h e 761 abates/h para Larvitar com esse bônus.
        let larvitar = &o.calculated[0];
        assert!((larvitar.xp_per_hour / 105e6 - 1.0).abs() < 0.2, "{larvitar:?}");
        assert_eq!((larvitar.source, larvitar.margin.round()), ("calculated", 17.0));
        assert_eq!((o.advice.action, o.advice.title.as_str()), ("test", "Teste Larvitar Nv 290"));
        assert!(o.advice.reason.starts_with("Pelo cálculo, ela deve render "), "{}", o.advice.reason);
        assert!(o.advice.reason.ends_with("3 hordas lá confirmam."), "{}", o.advice.reason);
        assert!(!o.advice.reason.contains("Falta a tipagem"));
    }

    #[test]
    fn hunt_recem_aberta_ja_vem_calculada_e_a_medida_corrige() {
        let (mut h, mut spot) = com_mapa(1_058.0);
        (spot.hunt, spot.level) = ("Larvitar".into(), 290);
        let o = h.outlook(&spot, 407, &eu(None), DAY);
        assert_eq!((o.advice.action, o.advice.title.as_str()), ("stay", "Fique em Larvitar Nv 290"));
        assert!(o.advice.reason.starts_with("Pelo cálculo, ela rende "), "{}", o.advice.reason);
        assert!(o.advice.reason.contains("Falta a tipagem do dia"));
        assert_eq!(o.advice.warn_about, None);

        // Lá rendeu bem menos que o calculado: a medida vence e manda voltar.
        h.records.push(registro(&("Larvitar", DAY, 3, 200.0 * xp_per_kill(290), 0), 290, 200.0));
        let o = h.outlook(&spot, 407, &eu(None), DAY);
        assert_eq!((o.advice.action, o.advice.title.as_str()), ("switch", "Troque para Ancient Pupitar Nv 150"));
    }

    #[test]
    fn a_tipagem_do_dia_muda_o_calculo() {
        let (mut h, spot) = com_mapa(1_058.0);
        let em = |h: &History, hunt: &str, nivel| h.outlook(&spot, nivel, &eu(None), DAY).calculated.into_iter().find(|c| c.hunt == hunt).unwrap();
        let larvitar = |h: &History| em(h, "Larvitar", 2_000);
        let normal = larvitar(&h).kills_per_hour;
        let caterpie = |h: &History| em(h, "Caterpie", 2_000);
        // Dia de Inseto: só a hunt de Inseto fica mais difícil.
        let facil = caterpie(&h).kills_per_hour;
        assert!(h.learn_day_type(DAY, 11));
        assert!(!h.learn_day_type(DAY, 11));
        assert!(caterpie(&h).kills_per_hour <= facil);
        assert_eq!(larvitar(&h).kills_per_hour, normal);
        // Medida feita ontem, em dia comum: hoje, em dia de Pedra, o cálculo dela também muda.
        h.records[0].day = DAY - 1;
        h.learn_day_type(DAY - 1, 0);
        h.learn_day_type(DAY, PEDRA);
        let aqui = em(&h, "Ancient Pupitar", 2_000).kills_per_hour;
        assert!(aqui < 0.95 * 1_058.0, "{aqui}");
        // Com o Shield do Novato, só o Tyranitar da pessoa fica mais forte.
        let aqui = em(&h, "Ancient Pupitar", 407).kills_per_hour;
        assert!(aqui > 1_058.0, "{aqui}");
    }

    /// Duas hunts que uma conta de verdade mediu com o mesmo Charizard, no mesmo dia de Veneno, com o
    /// Shield do Novato: Spinarak Nv 230 e Forretress Nv 440.
    #[test]
    fn uma_hunt_de_verdade_preve_a_outra() {
        const VENENO: Type = 7;
        let medida = |hunt: &str, level, kills_h: f64, coins| {
            Record { pokemon: "Charizard".into(), ..registro(&(hunt, DAY, 8, kills_h * xp_per_kill(level), coins), level, kills_h) }
        };
        let spinarak = medida("Spinarak", 230, 896.0, 799_100);
        let forretress = medida("Forretress", 440, 390.0, -88_900);
        let em = |r: &Record| Spot { trainer: "conta".into(), hunt: r.hunt.clone(), level: r.level, pokemon: "Charizard".into() };
        let calcula = |medidas: Vec<Record>, aqui: &Record, hunt: &str| {
            let mut h = History { records: medidas, ..History::default() };
            h.bonus.insert("conta".into(), 484.7);
            h.learn_day_type(DAY, VENENO);
            let area = |name: &str, level| Area { name: name.into(), level, others: Vec::new() };
            h.learn_areas(vec![area("Spinarak", 230), area("Forretress", 440), area("Sunkern", 200)]);
            h.outlook(&em(aqui), 458, &ActivePokemon { level: 455, ..eu(None) }, DAY).calculated.into_iter().find(|c| c.hunt == hunt).unwrap()
        };
        let perto = |a: f64, b: f64| (a / b - 1.0).abs() < 0.1;

        let c = calcula(vec![forretress.clone()], &forretress, "Spinarak");
        assert!(perto(c.kills_per_hour, 896.0) && perto(c.xp_per_hour, 120.73e6), "{c:?}");
        assert!((c.coins_per_hour - 799_100.0).abs() < 100_000.0, "{c:?}");
        let c = calcula(vec![spinarak.clone()], &spinarak, "Forretress");
        assert!(perto(c.kills_per_hour, 390.0) && perto(c.xp_per_hour, 118.24e6), "{c:?}");
        // Sunkern quase não machuca: não herda o gasto com poções de Forretress.
        let c = calcula(vec![spinarak.clone(), forretress], &spinarak, "Sunkern");
        // Lá, a conta mediu 996 abates e 897 mil Coins por hora.
        assert!(perto(c.kills_per_hour, 996.0) && perto(c.coins_per_hour, 897_200.0), "{c:?}");
    }

    /// Uma conta de verdade com o cartão "P2 IV 162 Q 1,600", em um dia de Veneno, com hunts que ela conhece.
    fn com_cartao(pokemon: &str, level: u32, hunts: &[(&str, u32)]) -> (History, Spot, ActivePokemon) {
        let mut h = History::default();
        h.learn_day_type(DAY, 7);
        h.learn_areas(hunts.iter().map(|&(name, level)| Area { name: name.into(), level, others: Vec::new() }).collect());
        let spot = Spot { trainer: "conta".into(), hunt: hunts[0].0.into(), level: hunts[0].1, pokemon: pokemon.into() };
        (h, spot, ActivePokemon { level, ..eu(Some(Card::new(2, 1.6, 162.0, false, false))) })
    }

    #[test]
    fn o_cartao_dispensa_esperar_hordas() {
        let (mut h, spot, me) = com_cartao("Blastoise", 562, &[("Larvitar", 290), ("Numel", 500), ("Sunkern", 200)]);
        let o = h.outlook(&spot, 564, &me, DAY);
        assert_eq!((o.advice.action, o.advice.title.as_str()), ("test", "Teste Numel Nv 500"));
        assert_eq!(o.calculated.len(), 3, "a hunt atual também vem calculada");

        // Larvitar é fácil para ele, e a medida sozinha não mostraria a força.
        h.records.push(Record { pokemon: "Blastoise".into(), ..registro(&("Larvitar", DAY, 60, 967.0 * xp_per_kill(290), 1_110_000), 290, 967.0) });
        let o = h.outlook(&spot, 564, &me, DAY);
        assert_eq!(o.advice.title, "Teste Numel Nv 500");
        assert!(o.advice.warn_about.is_some());
        let sem_cartao = ActivePokemon { card: None, ..me };
        let fraco = h.outlook(&spot, 564, &sem_cartao, DAY).calculated[0].kills_per_hour;
        assert!(o.calculated[0].kills_per_hour > 1.05 * fraco, "{fraco}");
    }

    #[test]
    fn hunts_que_derrubam_o_pokemon_ficam_de_fora() {
        let hunts = [("Parasect", 50), ("Magneton", 80), ("Vileplume", 70), ("Venomoth", 60), ("Tangela", 50)];
        let (mut h, spot, me) = com_cartao("Charizard", 85, &hunts);
        h.records.push(Record { pokemon: "Charizard".into(), ..registro(&("Parasect", DAY, 13, 823.0 * xp_per_kill(50), 240_800), 50, 823.0) });
        let calculadas = h.outlook(&spot, 85, &me, DAY).calculated;
        assert!(!calculadas.is_empty() && calculadas.iter().all(|c| c.hunt != "Magneton"), "{calculadas:?}");
        // O que ele perde em poções nunca passa muito do que a hunt paga.
        assert!(calculadas.iter().all(|c| c.coins_per_hour > -200_000.0), "{calculadas:?}");
    }

    #[test]
    fn medida_muito_diferente_corrige_o_cartao() {
        let (mut h, spot, me) = com_cartao("Charizard", 455, &[("Forretress", 440), ("Spinarak", 230)]);
        let spinarak = |h: &History| h.outlook(&spot, 458, &me, DAY).calculated.into_iter().find(|c| c.hunt == "Spinarak").unwrap();
        let mede = |kills_h: f64| Record { pokemon: "Charizard".into(), ..registro(&("Forretress", DAY, 8, kills_h * xp_per_kill(440), 0), 440, kills_h) };
        let cartao = spinarak(&h);
        h.records = vec![mede(390.0)];
        assert_eq!(spinarak(&h).kills_per_hour, cartao.kills_per_hour, "a medida confirma o cartão");
        // Um golpe ensinado por TM não aparece no cartão.
        h.records = vec![mede(650.0)];
        assert!(spinarak(&h).kills_per_hour > 1.03 * cartao.kills_per_hour);
        assert!(spinarak(&h).margin > cartao.margin);
        // A medida de ontem é de quando o Pokemon era mais fraco.
        h.records[0].day = DAY - 1;
        assert_eq!(spinarak(&h).kills_per_hour, cartao.kills_per_hour);
    }

    #[test]
    fn quem_ja_cai_aqui_nao_vai_para_onde_batem_mais_forte() {
        let (mut h, spot) = com_mapa(1_058.0);
        h.records[0].exits = 2;
        assert_eq!(h.outlook(&spot, 407, &eu(None), DAY).advice.action, "stay");
    }

    #[test]
    fn hunt_facil_demais_nao_vira_recomendacao_de_ficar() {
        let (mut h, spot) = com_mapa(960.0);
        // Larvitar ainda vence, mesmo calculada com a força mínima.
        assert_eq!(h.outlook(&spot, 407, &eu(None), DAY).advice.title, "Teste Larvitar Nv 290");
        h.records[0] = registro(&("Caterpie", DAY, 5, 960.0 * xp_per_kill(20), 0), 20, 960.0);
        let facil = Spot { hunt: "Caterpie".into(), level: 20, ..spot.clone() };
        assert_eq!(h.outlook(&facil, 407, &eu(None), DAY).advice.title, "Hunt fácil demais para comparar");
        // Uma medida em hunt difícil resolve, mesmo de volta à fácil.
        h.records.push(registro(&("Larvitar", DAY, 3, 500.0 * xp_per_kill(290), 0), 290, 500.0));
        let o = h.outlook(&facil, 407, &eu(None), DAY);
        assert_eq!(o.advice.title, "Troque para Larvitar Nv 290");
        assert_eq!(o.calculated[0].hunt, "Ancient Pupitar");
    }

    #[test]
    fn outland_de_outro_numero_e_a_mesma_hunt() {
        let (h, mut spot) = com_mapa(1_058.0);
        spot.hunt = "Ancient Pupitar · Outland 3".into();
        let o = h.outlook(&spot, 407, &eu(None), DAY);
        assert_eq!(o.advice.title, "Teste Larvitar Nv 290");
        assert!(!o.advice.reason.contains("mais XP/h que Ancient Pupitar Nv"), "{}", o.advice.reason);
    }

    #[test]
    fn nivel_novo_no_mapa_aposenta_a_medida_antiga() {
        let (mut h, mut spot) = com_mapa(1_058.0);
        (spot.hunt, spot.level) = ("Larvitar".into(), 290);
        h.learn_areas(vec![Area { name: "Ancient Pupitar".into(), level: 160, others: Vec::new() }]);
        let nomes = h.outlook(&spot, 407, &eu(None), DAY).calculated.into_iter().map(|c| (c.hunt, c.level)).collect::<Vec<_>>();
        assert!(nomes.contains(&("Ancient Pupitar".into(), 160)), "{nomes:?}");
    }

    #[test]
    fn pokemon_com_apelido_usa_os_tipos_do_cartao() {
        let (mut h, mut spot) = com_mapa(1_058.0);
        spot.pokemon = "Godzilla".into();
        h.records[0].pokemon = "Godzilla".into();
        assert!(h.outlook(&spot, 407, &eu(None), DAY).calculated.is_empty());
        assert_eq!(h.outlook(&spot, 407, &ActivePokemon { types: vec![PEDRA, 15], ..eu(None) }, DAY).calculated.len(), 2);
    }

    #[test]
    fn dia_do_jogo_vira_as_18h_de_brasilia() {
        let vespera = 1_798_577_999; // 29/12/2026 20:59:59 UTC, 17:59:59 em Brasília
        assert_eq!(game_day(vespera) + 1, game_day(vespera + 1));
    }
}
