//! HxH: quanto cada hunt rendeu de verdade, e o que o app sabe de cada uma.
//!
//! A hunt atual é medida pelo que os totais da sessão aumentam entre duas leituras. O "/h" que o jogo
//! mostra não serve: a sessão não zera na troca, então ele mistura todas as hunts que passaram por ela.
//! Com o quadro da sessão fechado, os abates saem do XP do treinador, que o jogo mostra sempre.
//! O cálculo das hunts e a recomendação ficam em `planner`.
use crate::captures::split_when_caught;
use crate::forecast::{is_shielded, species, total_xp, xp_per_kill, Species, Split, Type, WALK_SECS};
use crate::parser::{ActivePokemon, Area, MeterReading, PageSheet, Place, SlotTelemetry, XpBonus};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

/// Sem leitura boa por mais tempo que isto, não dá para saber o que aconteceu no meio.
const MAX_GAP_SECS: f64 = 150.0;
/// Ida ao Centro que ainda conta como custo da hunt: a equipe caiu e voltou.
const MAX_AWAY_SECS: f64 = 180.0;
pub(crate) const KEEP_DAYS: i64 = 30;
/// Menos que isto na tela só ocuparia espaço.
const MIN_LISTED_SECS: f64 = 30.0;
/// Abates de uma horda cheia.
pub(crate) const HORDE: u64 = 16;
/// Hordas que uma hunt precisa para a medida dela valer.
pub(crate) const READY_HORDES: u32 = 3;
/// Abates que já mostram se a hunt está muito longe do calculado.
const FIRST_KILLS: u64 = 3;
/// Quanto o ritmo costuma variar de uma horda para outra. Vale por 3 hordas quando há poucas medidas.
const USUAL_SPREAD: f64 = 0.10;
/// Nenhuma hunt chega a isto, nem por alguns segundos. XP que entra mais rápido veio de outro lugar.
const MAX_KILLS_PER_SEC: f64 = 0.5;
/// Abates que podem aparecer juntos em uma leitura só.
const BURST: f64 = 5.0;
/// Ao abrir, a página recebe de uma vez os abates feitos enquanto ela estava fechada. Por este tempo, mais
/// abates do que dá para fazer só andando não contam.
const OPENING_SECS: f64 = 30.0;
/// Quanto de caça entra na medida que o painel mostra ao lado do previsto.
const RECENT_SECS: f64 = 3_600.0;
/// Quanto de caça pode corrigir o cálculo, enquanto o ritmo for o mesmo da última hora.
const SETTLED_SECS: f64 = 4.0 * RECENT_SECS;
/// O ritmo pode mudar este tanto de uma hora para outra só pelos níveis que o Pokemon sobe.
const USUAL_DRIFT: f64 = 0.03;
/// A medida recente anda em pedaços deste tamanho.
const BLOCK_SECS: f64 = 300.0;

/// O dia do jogo vira às 18h de Brasília (21h UTC), quando muda a tipagem mais forte.
pub fn game_day(unix_secs: i64) -> i64 {
    (unix_secs + 3 * 3600).div_euclid(86_400)
}

/// Segundos até o dia do jogo virar.
pub fn secs_left_today(unix_secs: i64) -> f64 {
    (86_400 - (unix_secs + 3 * 3600).rem_euclid(86_400)) as f64
}

/// O que a conta mostra agora. Não depende do quadro da sessão estar aberto.
#[derive(Debug, Clone, PartialEq)]
pub struct Situation {
    pub trainer: String,
    pub trainer_level: u32,
    /// Quanto do nível atual o treinador já fez, de 0 a 1.
    pub trainer_progress: f64,
    pub active: ActivePokemon,
    /// `None` fora das hunts.
    pub hunt: Option<(String, u32)>,
    pub xp_bonus: Option<XpBonus>,
    pub shielded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Spot {
    pub(crate) trainer: String,
    pub(crate) hunt: String,
    pub(crate) level: u32,
    pub(crate) pokemon: String,
    /// Número do Pokemon no jogo: dois da mesma espécie na mesma conta são diferentes. Vazio se o app não leu.
    pub(crate) id: String,
}

impl Spot {
    /// O mesmo Pokemon no mesmo lugar. O número dele pode faltar em uma leitura.
    fn is(&self, other: &Spot) -> bool {
        let same_id = self.id == other.id || self.id.is_empty() || other.id.is_empty();
        self.pokemon == other.pokemon && same_id && self.is_place_of(other)
    }

    fn is_place_of(&self, other: &Spot) -> bool {
        (&self.trainer, &self.hunt, self.level) == (&other.trainer, &other.hunt, other.level)
    }
}

impl Situation {
    /// Nada mudou além do progresso dentro do nível.
    pub fn is_like(&self, other: &Situation) -> bool {
        let without_progress = |s: &Situation| Situation { trainer_progress: 0.0, active: ActivePokemon { progress: 0.0, ..s.active.clone() }, ..s.clone() };
        without_progress(self) == without_progress(other)
    }

    fn read(t: &SlotTelemetry) -> Option<Self> {
        let trainer_level = t.level.parse().ok().filter(|_| !t.trainer.is_empty() && !t.active.name.is_empty())?;
        Some(Situation {
            trainer: t.trainer.clone(),
            trainer_level,
            trainer_progress: t.trainer_progress.unwrap_or(0.0),
            active: t.active.clone(),
            hunt: if let Place::Hunt { name, level } = &t.place { Some((name.clone(), *level)) } else { None },
            xp_bonus: t.xp_bonus,
            shielded: t.shielded.unwrap_or(is_shielded(trainer_level)),
        })
    }
}

/// Os totais pelo XP do treinador: cada abate de uma hunt dá sempre o mesmo XP.
fn read_trainer_xp(t: &SlotTelemetry) -> Option<MeterReading> {
    let Place::Hunt { level, .. } = &t.place else { return None };
    let trainer_level: f64 = t.level.parse().ok()?;
    let bonus = t.xp_bonus?.trainer;
    let (from, to) = (total_xp(trainer_level), total_xp(trainer_level + 1.0));
    let xp = from + (to - from) * t.trainer_progress?;
    let kills = xp / (xp_per_kill(*level) * (1.0 + bonus / 100.0));
    Some(MeterReading { xp_bonus: bonus, xp: xp as u64, coins: None, kills: kills.round() as u64 })
}

/// Níveis com a parte já feita do próximo: 407,45 é o nível 407 com 45% da barra.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Levels {
    pub trainer: f64,
    pub pokemon: f64,
}

impl Levels {
    fn read(t: &SlotTelemetry) -> Self {
        Levels {
            trainer: t.level.parse().unwrap_or(0.0) + t.trainer_progress.unwrap_or(0.0),
            pokemon: f64::from(t.active.level) + t.active.progress,
        }
    }
}

/// Um trecho medido, pronto para somar ao histórico.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub(crate) spot: Spot,
    pub(crate) xp_bonus: f64,
    pub(crate) secs: f64,
    pub(crate) xp: u64,
    pub(crate) coins: Option<i64>,
    pub(crate) kills: u64,
    pub(crate) away: bool,
    pub(crate) pokemon_level: u32,
    /// Ficha do Pokemon no fim do trecho, de `build_of`.
    pub(crate) build: Option<String>,
    /// IVs e refino de cada atributo, quando o app sabe.
    pub(crate) split: Option<Split>,
    /// Níveis no começo e no fim do trecho.
    pub(crate) from: Levels,
    pub(crate) to: Levels,
}

struct Mark {
    spot: Spot,
    reading: MeterReading,
    levels: Levels,
    /// Quando os totais mudaram pela última vez.
    at: Instant,
    seen: Instant,
    away_since: Option<Instant>,
    /// Foi ao Centro e voltou desde a última vez que os totais mudaram.
    came_back: bool,
}

/// O que o cartão mostra da força do Pokemon, sem o nível. `None` quando o app não leu a espécie ou o cartão.
/// Dois com o mesmo cartão só rendem o mesmo se os IVs de cada atributo, em `Split`, também são iguais.
pub(crate) fn build_of(active: &ActivePokemon) -> Option<String> {
    let ActivePokemon { card, z_move, area_move, refine, demoralized, .. } = active;
    species(&active.species).or_else(|| species(&active.name))?;
    let name = if active.species.is_empty() { &active.name } else { &active.species };
    let z_move = z_move.map(|z| (z.kind, z.starter));
    Some(format!("{name} {} {z_move:?} {area_move} {refine} {demoralized}", card.as_ref()?.key()))
}

/// Acompanha uma conta e devolve um trecho sempre que os totais aumentam.
#[derive(Default)]
pub struct HuntMeter {
    mark: Option<Mark>,
    situation: Option<Situation>,
    /// Quando a página voltou a mostrar a hunt, depois de abrir ou de uma queda de conexão.
    opened: Option<Instant>,
}

impl HuntMeter {
    pub fn on_telemetry(&mut self, t: &SlotTelemetry, now: Instant) -> Option<Sample> {
        if t.is_conflict || t.is_reconnecting || t.is_blank || t.is_login {
            *self = Self::default();
            return None;
        }
        self.situation = Situation::read(t).or_else(|| self.situation.take());
        let reading = t.meter.clone().or_else(|| read_trainer_xp(t));
        let (hunt, level) = match &t.place {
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
        // Sem nenhum total na tela: se ele voltar logo, o que aumentou cobre o intervalo.
        let reading = reading?;
        let spot = Spot { trainer: t.trainer.clone(), hunt, level, pokemon: t.active.name.clone(), id: t.active.id.clone() };
        let new_mark = Mark { spot, reading: reading.clone(), levels: Levels::read(t), at: now, seen: now, away_since: None, came_back: false };
        let Some(mark) = &mut self.mark else {
            self.mark = Some(new_mark);
            return None;
        };

        let since = |start: Instant| now.duration_since(start).as_secs_f64();
        let opening = since(*self.opened.get_or_insert(now)) <= OPENING_SECS && !t.active.area_move;
        let away_secs = mark.away_since.take().map(|start| {
            mark.came_back = true;
            since(start)
        });
        // Depois de uma queda, quem volta a campo pode ser outro; o tempo perdido é de quem caiu.
        let same_spot = mark.spot.is(&new_mark.spot) || mark.came_back && mark.spot.is_place_of(&new_mark.spot);
        // Quem cai perde XP. Sem o quadro da sessão, a conta segue a partir do que sobrou.
        if same_spot && mark.came_back && mark.reading.coins.is_none() && reading.coins.is_none() && reading.xp < mark.reading.xp {
            (mark.reading, mark.seen) = (reading, now);
            return None;
        }
        let old = &mark.reading;
        let continuous = same_spot
            && old.xp_bonus == reading.xp_bonus
            // Os dois jeitos de medir não se misturam.
            && old.coins.is_some() == reading.coins.is_some()
            && since(mark.seen) <= MAX_GAP_SECS
            && away_secs.is_none_or(|secs| secs <= MAX_AWAY_SECS)
            // Totais menores: a sessão foi zerada no jogo.
            && reading.xp >= old.xp
            && reading.kills >= old.kills
            && !(opening && (reading.kills - old.kills) as f64 > 3.0 + since(mark.at) / WALK_SECS)
            && (reading.coins.is_some() || (reading.kills - old.kills) as f64 <= BURST + MAX_KILLS_PER_SEC * since(mark.at));
        if !continuous {
            self.mark = Some(new_mark);
            return None;
        }
        // Sem abate ainda, o tempo segue acumulando até o próximo.
        if reading.kills == old.kills {
            mark.seen = now;
            return None;
        }
        let is_same = mark.spot.is(&new_mark.spot);
        let sample = Sample {
            spot: mark.spot.clone(),
            xp_bonus: reading.xp_bonus,
            secs: since(mark.at),
            xp: reading.xp - old.xp,
            coins: reading.coins.zip(old.coins).map(|(new, old)| new - old),
            kills: reading.kills - old.kills,
            away: mark.came_back,
            pokemon_level: t.active.level,
            build: build_of(&t.active).filter(|_| is_same),
            split: t.active.card.and_then(|c| c.split()).filter(|_| is_same),
            from: mark.levels,
            to: new_mark.levels,
        };
        self.mark = Some(new_mark);
        Some(sample)
    }

    /// Última situação legível da conta.
    pub fn situation(&self) -> Option<&Situation> {
        self.situation.as_ref()
    }
}

/// Um pedaço da caça recente.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Block {
    pub secs: f64,
    pub kills: u64,
    /// Soma dos níveis do Pokemon em cada abate, e em quantos abates o app leu o nível.
    pub level_sum: f64,
    pub level_kills: u64,
}

/// O que uma conta fez em uma hunt em um dia do jogo.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Record {
    pub trainer: String,
    pub hunt: String,
    pub level: u32,
    pub pokemon: String,
    /// Ficha do Pokemon, de `build_of`. Vazia nas versões até a 0.1.7 e quando o app não leu o cartão.
    pub build: String,
    /// Número do Pokemon no jogo, e os IVs e o refino de cada atributo dele. Novos na 0.1.8.
    pub id: String,
    pub split: Option<Split>,
    pub day: i64,
    pub secs: f64,
    /// XP sem os bônus, para comparar hunts feitas com boosts diferentes.
    pub base_xp: f64,
    pub coins: i64,
    pub kills: u64,
    /// Abates medidos sem as Coins na tela.
    pub kills_without_coins: u64,
    /// Idas ao Centro no meio da hunt.
    pub exits: u32,
    /// Hordas medidas, com a soma e a soma dos quadrados dos segundos por abate de cada uma.
    pub hordes: u32,
    pub pace: f64,
    pub pace_squared: f64,
    /// Horda que ainda não fechou.
    pub open_secs: f64,
    pub open_kills: u64,
    /// As últimas 4 horas de caça, do pedaço mais antigo para o mais novo. As versões até a 0.1.6 não guardavam.
    pub recent: Vec<Block>,
}

impl Record {
    /// É do Pokemon com este nome e este número. Sem um dos números, vale o nome.
    pub fn is_of(&self, pokemon: &str, id: &str) -> bool {
        self.pokemon == pokemon && (self.id == id || self.id.is_empty() || id.is_empty())
    }

    /// Só a última hora de caça, com o nível que o Pokemon tinha nela.
    pub fn lately(&self) -> Option<Record> {
        self.piece(self.hour_before(self.recent.len())..self.recent.len())
    }

    /// A caça que corrige o cálculo: a última hora e as que vieram antes dela no mesmo ritmo. Quanto mais
    /// longa, menos a sorte pesa, mas um ritmo antigo diferente não mostra o que o Pokemon rende agora.
    pub fn settled(&self) -> Option<Record> {
        let end = self.recent.len();
        let mut start = self.hour_before(end);
        let mut whole = self.piece(start..end)?;
        while start > 0 {
            let from = self.hour_before(start);
            if !self.piece(from..start).is_some_and(|older| whole.has_pace_of(&older)) {
                break;
            }
            start = from;
            whole = self.piece(start..end)?;
        }
        Some(whole)
    }

    /// Onde começa a hora de caça que termina no pedaço `end`.
    fn hour_before(&self, end: usize) -> usize {
        let mut secs = 0.0;
        (0..end).rev().find(|&i| {
            secs += self.recent[i].secs;
            secs >= RECENT_SECS
        }).unwrap_or(0)
    }

    fn piece(&self, blocks: std::ops::Range<usize>) -> Option<Record> {
        let recent = self.recent[blocks].to_vec();
        let (secs, kills) = recent.iter().fold((0.0, 0), |(secs, kills), b| (secs + b.secs, kills + b.kills));
        if kills == 0 || self.kills == 0 {
            return None;
        }
        let share = kills as f64 / self.kills as f64;
        let hordes = self.hordes.min((kills / HORDE) as u32);
        let of_hordes = if self.hordes > 0 { f64::from(hordes) / f64::from(self.hordes) } else { 0.0 };
        Some(Record {
            secs,
            kills,
            base_xp: self.base_xp * share,
            coins: (self.coins as f64 * share) as i64,
            kills_without_coins: (self.kills_without_coins as f64 * share).round() as u64,
            hordes,
            pace: self.pace * of_hordes,
            pace_squared: self.pace_squared * of_hordes,
            recent,
            ..self.clone()
        })
    }

    /// A diferença de ritmo para outro trecho da mesma caça cabe na sorte e nos níveis que o Pokemon subiu.
    fn has_pace_of(&self, other: &Record) -> bool {
        let hordes = |r: &Record| r.kills as f64 / HORDE as f64;
        let luck = self.spread() * (1.0 / hordes(self) + 1.0 / hordes(other)).sqrt();
        let ratio = other.per_hour(other.kills as f64) / self.per_hour(self.kills as f64);
        (ratio - 1.0).abs() <= USUAL_DRIFT + 2.0 * luck
    }

    /// Soma outro dia da mesma hunt.
    pub fn absorb(&mut self, r: &Record) {
        self.secs += r.secs;
        self.base_xp += r.base_xp;
        self.coins += r.coins;
        self.kills += r.kills;
        self.kills_without_coins += r.kills_without_coins;
        self.exits += r.exits;
        self.hordes += r.hordes;
        self.pace += r.pace;
        self.pace_squared += r.pace_squared;
        self.recent.extend(r.recent.iter().cloned());
    }

    fn add_recent(&mut self, sample: &Sample) {
        if self.recent.last().is_none_or(|b| b.secs >= BLOCK_SECS) {
            self.recent.push(Block::default());
        }
        let block = self.recent.last_mut().expect("acabou de entrar um pedaço");
        block.secs += sample.secs;
        block.kills += sample.kills;
        if sample.pokemon_level > 0 {
            block.level_sum += f64::from(sample.pokemon_level) * sample.kills as f64;
            block.level_kills += sample.kills;
        }
        let mut extra = self.recent.iter().map(|b| b.secs).sum::<f64>() - SETTLED_SECS;
        while extra >= self.recent[0].secs {
            extra -= self.recent.remove(0).secs;
        }
    }

    pub fn ready(&self) -> bool {
        self.hordes >= READY_HORDES
    }

    /// Já dá para conferir o cálculo, com uma margem larga que diminui a cada abate.
    pub fn started(&self) -> bool {
        self.kills >= FIRST_KILLS
    }

    pub fn per_hour(&self, total: f64) -> f64 {
        total * 3600.0 / self.secs
    }

    /// Coins que sobram em cada abate. `None` quando nenhum foi medido com as Coins na tela.
    pub fn coins_per_kill(&self) -> Option<f64> {
        let kills = self.kills.saturating_sub(self.kills_without_coins);
        (kills > 0).then(|| self.coins as f64 / kills as f64)
    }

    pub fn coins_per_hour(&self) -> Option<f64> {
        Some(self.coins_per_kill()? * self.per_hour(self.kills as f64))
    }

    /// Nível médio do Pokemon na caça recente.
    pub fn pokemon_level(&self) -> Option<f64> {
        let (sum, kills) = self.recent.iter().fold((0.0, 0), |(sum, kills), b| (sum + b.level_sum, kills + b.level_kills));
        (kills > 0).then(|| sum / kills as f64)
    }

    /// Margem de erro do ritmo medido, com 90% de confiança.
    pub fn margin(&self) -> f64 {
        let hordes = if self.ready() { f64::from(self.hordes) } else { self.kills.max(1) as f64 / HORDE as f64 };
        1.65 * self.spread() / hordes.sqrt()
    }

    /// Quanto o ritmo varia de uma horda para outra nesta caça.
    fn spread(&self) -> f64 {
        if !self.ready() {
            return USUAL_SPREAD;
        }
        let n = f64::from(self.hordes);
        let mean = self.pace / n;
        let spread = if mean > 0.0 { (self.pace_squared - n * mean * mean).max(0.0) / (mean * mean) } else { 0.0 };
        ((3.0 * USUAL_SPREAD.powi(2) + spread) / (3.0 + n - 1.0)).sqrt()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    pub(crate) records: Vec<Record>,
    /// Último bônus de XP visto em cada conta.
    pub(crate) bonus: HashMap<String, f64>,
    /// Hunts conhecidas, pelo nome. Os níveis só aparecem dentro do jogo.
    pub(crate) areas: BTreeMap<String, Area>,
    /// Tipagem de cada dia do jogo.
    pub(crate) day_types: BTreeMap<i64, Type>,
    /// IVs e refino de cada atributo dos Pokemon que já estiveram em campo ou com a ficha aberta, pelo número.
    pub(crate) splits: BTreeMap<String, Split>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HuntSummary {
    pub hunt: String,
    pub level: u32,
    pub pokemon: String,
    /// Nível médio do Pokemon na medida, ou o de agora em um cálculo.
    pub pokemon_level: Option<f64>,
    pub secs: f64,
    /// Com o bônus de XP que a conta tem agora.
    pub xp_per_hour: f64,
    /// `None` quando a hunt só foi medida com o quadro da sessão fechado.
    pub coins_per_hour: Option<f64>,
    pub kills_per_hour: f64,
    pub exits: u32,
    /// "measuring" | "measured" | "calculated"
    pub source: &'static str,
    /// XP de cada abate, sem o bônus.
    pub xp_per_kill: f64,
    /// Margem de erro, em %.
    pub margin: f64,
    /// Abates medidos que entraram no número, desta conta ou de outra com o mesmo Pokemon.
    pub known_kills: u64,
}

/// Todas as Outlands têm os mesmos Pokemon, no mesmo nível: "Dragonite · Outland 2" é Dragonite.
pub(crate) fn area_name(hunt: &str) -> &str {
    hunt.split(" · ").next().unwrap_or(hunt)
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

    /// Põe no Pokemon em campo os IVs e o refino de cada atributo, que o cartão não mostra. Eles vêm da ficha
    /// dele, se a pessoa abriu uma vez, ou do histórico de capturas do jogo. Devolve se havia novidade.
    pub fn complete(&mut self, active: &mut ActivePokemon, sheet: Option<&PageSheet>, captures: &str) -> bool {
        let mut is_new = false;
        if let Some((id, split)) = sheet.and_then(PageSheet::read) {
            is_new = self.splits.insert(id, split) != Some(split);
        }
        let Some(card) = active.card.as_mut().filter(|_| !active.id.is_empty()) else { return is_new };
        if !self.splits.contains_key(&active.id) {
            if let Some(split) = split_when_caught(captures, &active.id) {
                self.splits.insert(active.id.clone(), split);
                is_new = true;
            }
        }
        if let Some(split) = self.splits.get(&active.id) {
            *card = card.with_split(split);
        }
        is_new
    }

    pub fn known_areas(&self) -> usize {
        self.areas.len()
    }

    /// Selvagens de uma hunt. Vazio quando o app não conhece o Pokemon.
    pub(crate) fn wild(&self, hunt: &str) -> Vec<&'static Species> {
        let name = area_name(hunt);
        let others = self.areas.get(name).map(|a| a.others.as_slice()).unwrap_or_default();
        let Some(main) = species(name) else { return Vec::new() };
        std::iter::once(main).chain(others.iter().filter_map(|o| species(o))).collect()
    }

    fn bonus_factor(&self, trainer: &str) -> f64 {
        1.0 + self.bonus.get(trainer).copied().unwrap_or(0.0) / 100.0
    }

    pub fn add(&mut self, sample: Sample, day: i64) {
        let (spot, xp_bonus) = (sample.spot.clone(), sample.xp_bonus);
        let name = area_name(&spot.hunt).to_string();
        let others = self.areas.get(&name).map(|a| a.others.clone()).unwrap_or_default();
        self.learn_areas(vec![Area { name, level: spot.level, others }]);
        self.bonus.insert(spot.trainer.clone(), xp_bonus);
        // Outro cartão ou outros golpes: o que ele rendia antes não vale mais.
        let mut changed = false;
        if let Some(build) = &sample.build {
            for r in self.records.iter_mut().filter(|r| r.trainer == spot.trainer && r.is_of(&spot.pokemon, &spot.id) && r.build != *build) {
                if !r.build.is_empty() {
                    r.recent.clear();
                    changed = true;
                }
                r.build.clone_from(build);
            }
        }
        let found = self.records.iter().position(|r| {
            r.day == day && r.trainer == spot.trainer && r.hunt == spot.hunt && r.level == spot.level && r.is_of(&spot.pokemon, &spot.id)
        });
        let index = found.unwrap_or_else(|| {
            self.records.retain(|r| day - r.day < KEEP_DAYS);
            let Spot { trainer, hunt, level, pokemon, .. } = spot.clone();
            self.records.push(Record { trainer, hunt, level, pokemon, day, ..Record::default() });
            self.records.len() - 1
        });
        let record = &mut self.records[index];
        if let Some(build) = &sample.build {
            record.build.clone_from(build);
        }
        if !spot.id.is_empty() {
            record.id.clone_from(&spot.id);
        }
        record.split = sample.split.or(record.split);
        record.secs += sample.secs;
        record.base_xp += sample.xp as f64 / (1.0 + xp_bonus / 100.0);
        record.kills += sample.kills;
        match sample.coins {
            Some(coins) => record.coins += coins,
            None => record.kills_without_coins += sample.kills,
        }
        record.exits += u32::from(sample.away);
        // O trecho em que a força mudou tem um pouco de cada.
        if !changed {
            record.add_recent(&sample);
        }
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

    /// O que cada hunt rendeu na última vez que a conta caçou nela, nos últimos 30 dias, da que rende mais XP
    /// para a que rende menos. Somar os dias juntaria níveis muito diferentes do Pokemon.
    pub fn summary(&self, trainer: &str, day: i64) -> Vec<HuntSummary> {
        let bonus = self.bonus_factor(trainer);
        let mut last: HashMap<(&str, u32, &str), &Record> = HashMap::new();
        for r in self.records.iter().filter(|r| r.trainer == trainer && (0..KEEP_DAYS).contains(&(day - r.day)) && r.secs >= MIN_LISTED_SECS) {
            let kept = last.entry((&r.hunt, r.level, &r.pokemon)).or_insert(r);
            if r.day > kept.day {
                *kept = r;
            }
        }
        let mut list: Vec<HuntSummary> = last
            .into_values()
            .map(|r| r.lately().unwrap_or_else(|| r.clone()))
            .map(|t| {
                let hours = t.secs / 3600.0;
                HuntSummary {
                    xp_per_hour: t.base_xp * bonus / hours,
                    coins_per_hour: t.coins_per_hour(),
                    kills_per_hour: t.kills as f64 / hours,
                    xp_per_kill: xp_per_kill(t.level),
                    source: if t.ready() { "measured" } else { "measuring" },
                    margin: t.margin() * 100.0,
                    pokemon_level: t.pokemon_level(),
                    known_kills: t.kills,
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
    use crate::forecast::{Card, ZMove};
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
        assert_eq!((r[0].xp_per_hour.round(), r[0].coins_per_hour.unwrap().round()), (360_000.0, 3_600.0));
        assert_eq!((r[1].xp_per_hour.round(), r[1].coins_per_hour.unwrap().round()), (180_000.0, 18_000.0));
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
        assert_eq!(lido.summary("conta", DAY)[0].coins_per_hour.unwrap().round(), -7_200.0);
        assert!(lido.summary("outra", DAY).is_empty());
        assert!(lido.summary("conta", DAY + KEEP_DAYS).is_empty());

        let sample = Sample {
            spot: Spot { trainer: "conta".into(), hunt: "Nova".into(), level: 1, pokemon: String::new(), id: String::new() },
            xp_bonus: 0.0, secs: 1.0, xp: 1, coins: None, kills: 1, away: false, pokemon_level: 1, build: None, split: None,
            from: Levels::default(), to: Levels::default(),
        };
        lido.add(sample, DAY + KEEP_DAYS);
        assert_eq!(lido.records.len(), 1, "o arquivo não cresce para sempre");
    }

    #[test]
    fn os_ivs_de_cada_atributo_vem_da_captura_ou_da_ficha() {
        use crate::forecast::Card;
        let em_campo = |id: &str, iv, refine| ActivePokemon {
            id: id.into(), card: Some(Card::new(3, 1.571, iv, false, false).with_marks(refine, false)), ..ActivePokemon::default()
        };
        let capturas = r#"[{"em":1,"id":41,"nome":"Eevee","level":80,"ivs":{"hp":20,"atk":26,"def":21,"spAtk":17,"spDef":22,"speed":21}},{"id":42}]"#;
        let ivs = [20.0, 26.0, 21.0, 17.0, 22.0, 21.0];
        let mut h = History::default();
        let mut eevee = em_campo("41", 127.0, 0);
        assert!(h.complete(&mut eevee, None, capturas));
        assert_eq!(eevee.card.unwrap().split(), Some(Split { ivs, refine: [0.0; 6] }));

        // O jogo só guarda as 100 últimas capturas, e o app lembra das que já usou, mesmo depois de fechar.
        let mut h: History = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
        let mut eevee = em_campo("41", 127.0, 0);
        assert!(!h.complete(&mut eevee, None, "[]") && eevee.card.unwrap().split().is_some());

        // Refinado, só a ficha diz onde. A de outro Pokemon não vale para este.
        let ficha = |id: &str| PageSheet {
            id: id.into(), ivs: ivs.map(|iv| format!("IV {iv}")).to_vec(),
            refine: ["hp", "atk", "def", "spAtk", "spDef"].map(|s| (s.to_string(), if s == "atk" { "+3" } else { "·" }.to_string())).to_vec(),
        };
        let mut eevee = em_campo("41", 127.0, 3);
        assert!(h.complete(&mut eevee, Some(&ficha("#40")), capturas));
        assert_eq!(eevee.card.unwrap().split(), None);
        assert!(h.complete(&mut eevee, Some(&ficha("#41")), capturas));
        assert_eq!(eevee.card.unwrap().split(), Some(Split { ivs, refine: [0.0, 3.0, 0.0, 0.0, 0.0, 0.0] }));
        assert!(!h.complete(&mut eevee, Some(&ficha("#41")), capturas), "nada de novo para salvar");

        // Um capturado pode ter o mesmo cartão dos iniciais, com os IVs em outro lugar.
        let gemeo = r#"[{"em":1,"id":44,"nome":"Blastoise","level":80,"ivs":{"hp":32,"atk":32,"def":32,"spAtk":32,"spDef":2,"speed":32}}]"#;
        let mut igual_ao_inicial = em_campo("44", 162.0, 0);
        igual_ao_inicial.card = Some(Card::new(2, 1.6, 162.0, false, false));
        let mut h = History::default();
        h.complete(&mut igual_ao_inicial, None, gemeo);
        assert_eq!(igual_ao_inicial.card.unwrap().split().unwrap().ivs, [32.0, 32.0, 32.0, 32.0, 2.0, 32.0]);

        // Ficha ainda carregando, ou Pokemon sem número: fica a média.
        let mut outro = em_campo("", 127.0, 0);
        assert!(!h.complete(&mut outro, Some(&PageSheet { id: "#43".into(), ..PageSheet::default() }), capturas));
        assert_eq!(outro.card.unwrap().split(), None);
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

    #[test]
    fn dia_do_jogo_vira_as_18h_de_brasilia() {
        let vespera = 1_798_577_999; // 29/12/2026 20:59:59 UTC, 17:59:59 em Brasília
        assert_eq!(game_day(vespera) + 1, game_day(vespera + 1));
        assert_eq!((secs_left_today(vespera), secs_left_today(vespera + 1)), (1.0, 86_400.0));
    }

    #[test]
    fn a_situacao_nao_depende_da_sessao_aberta() {
        let mut meter = HuntMeter::default();
        let mut le = |texto: &str| {
            assert!(meter.on_telemetry(&parse_hud_snapshot(1, "", texto), Instant::now()).is_none());
            meter.situation().cloned()
        };
        let s = le("conta\nNv 407\nLarvitar · nível 290\nTyranitar Nv 350\npoder 12.345\n").unwrap();
        assert_eq!((s.trainer_level, s.hunt, s.active.level), (407, Some(("Larvitar".into(), 290)), 350));
        // Com a equipe fora da tela por um instante, vale a última leitura. Com a conta fora do ar, nenhuma.
        assert!(le("conta\nNv 407\nLarvitar · nível 290\n").is_some());
        assert!(le("conta\nNv 407\nSem conexão\n").is_none());
    }

    #[test]
    fn a_medida_guarda_o_nivel_do_pokemon() {
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        c.caca(5, 1_000, 0);
        assert_eq!(c.history.records[0].pokemon_level(), Some(350.0));
        let antiga: Record = serde_json::from_str(r#"{"hunt": "Larvitar", "kills": 48, "secs": 200.0, "level_sum": 9.0}"#).unwrap();
        assert!(antiga.pokemon_level().is_none() && antiga.lately().is_none());
    }

    #[test]
    fn o_real_do_painel_e_o_da_ultima_hora_de_caca() {
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        c.caca(200, 1_000, 10);
        let ritmo = |c: &Conta| c.history.records[0].lately().map(|r| (r.kills as f64 / r.secs, r.secs));
        assert_eq!(ritmo(&c).unwrap().0, 0.1);
        // Depois de uma hora em outro ritmo, só ele vale, mas o dia continua guardado.
        for _ in 0..360 {
            (c.xp, c.kills) = (c.xp + 2_000, c.kills + 2);
            c.le(10);
        }
        let (abates, segundos) = ritmo(&c).unwrap();
        assert!(abates == 0.2 && (3_300.0..=3_600.0).contains(&segundos), "{abates} {segundos}");
        let dia = &c.history.records[0];
        assert!(dia.kills == 1_920 && dia.recent.len() <= 49, "{}", dia.recent.len());
        assert_eq!(dia.lately().unwrap().base_xp, 1_000.0 / 2.0 * dia.lately().unwrap().kills as f64);
        assert_eq!(c.resumo()[0].kills_per_hour.round(), 720.0);
    }

    #[test]
    fn horas_no_mesmo_ritmo_se_somam_e_as_de_outro_ritmo_nao() {
        // Abates por hora em cada hora de caça, e quantas delas corrigem o cálculo.
        for (horas, somadas) in [
            // Uma noite de verdade: só a sorte e alguns níveis separam uma hora da outra.
            (&[1_041.0, 1_052.0, 1_048.0, 1_068.0, 1_067.0, 1_066.0][..], 4.0),
            // Uma conta de verdade rendeu 955 por três horas, e depois 1.049.
            (&[955.0, 955.0, 955.0, 1_049.0][..], 1.0),
            (&[700.0, 1_049.0, 1_049.0][..], 2.0),
            (&[1_049.0][..], 1.0),
        ] {
            let mut r = Record::default();
            for ritmo in horas {
                let kills = HORDE;
                let secs = kills as f64 * 3600.0 / ritmo;
                for i in 0..(ritmo / kills as f64) as u32 {
                    // Cada horda varia 6%, como nessas contas.
                    let secs = secs * if i % 2 == 0 { 0.94 } else { 1.06 };
                    let spot = Spot { trainer: String::new(), hunt: String::new(), level: 500, pokemon: String::new(), id: String::new() };
                    r.add_recent(&Sample {
                        spot, xp_bonus: 0.0, secs, xp: 0, coins: None, kills, away: false, pokemon_level: 900, build: None, split: None,
                        from: Levels::default(), to: Levels::default(),
                    });
                    r.kills += kills;
                    r.hordes += 1;
                    r.pace += secs / kills as f64;
                    r.pace_squared += (secs / kills as f64).powi(2);
                }
            }
            let (usada, ultima) = (r.settled().unwrap(), r.lately().unwrap());
            assert!((usada.secs / 3600.0 - somadas).abs() < 0.15, "{horas:?}: {}", usada.secs / 3600.0);
            assert!(ultima.secs < 3_950.0 && usada.margin() <= ultima.margin(), "{} {}", ultima.secs, usada.margin());
        }
    }

    #[test]
    fn abates_que_chegam_juntos_ao_abrir_nao_contam() {
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        // Feitos com a página fechada, chegam de uma vez.
        (c.xp, c.kills) = (12_000, 12);
        c.le(10);
        assert!(c.history.records.is_empty());
        c.caca(2, 1_000, 0);
        assert_eq!(c.history.records[0].kills, 12);
        // Com a página já aberta há mais tempo, uma leitura atrasada vale.
        (c.xp, c.kills) = (c.xp + 12_000, c.kills + 12);
        c.le(10);
        assert_eq!(c.history.records[0].kills, 24);
        // Uma queda de conexão começa de novo.
        c.aviso = "Sessão caiu. Reconectando...";
        c.le(10);
        c.aviso = "";
        c.le(10);
        (c.xp, c.kills) = (c.xp + 12_000, c.kills + 12);
        c.le(10);
        assert_eq!(c.history.records[0].kills, 24);
    }

    #[test]
    fn pokemon_mais_forte_recomeca_a_medida() {
        let mut c = Conta::em("Larvitar · nível 290");
        let mut t = parse_hud_snapshot(1, "", "conta\nNv 407\nLarvitar · nível 290\nTyranitar Nv 350\npoder 12.345\n");
        t.xp_bonus = Some(XpBonus { trainer: 0.0, pokemon: 0.0 });
        t.trainer_progress = Some(0.1);
        t.active.card = Some(Card::new(2, 1.6, 162.0, false, false));
        let barra = 3.0 * xp_per_kill(290) / (total_xp(408.0) - total_xp(407.0));
        let le = |c: &mut Conta, t: &mut SlotTelemetry| {
            c.now += Duration::from_secs(10);
            t.trainer_progress = t.trainer_progress.map(|p| p + barra);
            if let Some(sample) = c.meter.on_telemetry(t, c.now) {
                c.history.add(sample, DAY);
            }
            c.history.records.first().map_or(0, |r| r.recent.iter().map(|b| b.kills).sum::<u64>())
        };
        for _ in 0..5 {
            le(&mut c, &mut t);
        }
        assert_eq!(le(&mut c, &mut t), 15);
        // O cartão que some por um instante não muda nada.
        let card = t.active.card.take();
        assert_eq!(le(&mut c, &mut t), 18);
        t.active.card = card;
        assert_eq!(le(&mut c, &mut t), 21);
        // Aprendeu um Z-Move: o que ele rendia antes não vale mais.
        t.active.z_move = Some(ZMove { kind: 1, starter: false });
        assert_eq!(le(&mut c, &mut t), 0);
        assert_eq!(le(&mut c, &mut t), 3);
        assert_eq!(c.history.records[0].kills, 27, "o dia continua guardado");
    }

    #[test]
    fn o_resumo_mostra_a_ultima_vez_em_cada_hunt() {
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        c.caca(30, 1_000, 10);
        let mut antigo = c.history.records[0].clone();
        (antigo.day, antigo.secs) = (DAY - 3, antigo.secs * 4.0);
        antigo.recent.clear();
        // Um dia que ainda não chegou só existe se o relógio do computador estava errado.
        c.history.records.push(Record { day: DAY + 2, ..antigo.clone() });
        c.history.records.insert(0, antigo);
        let r = c.resumo();
        assert_eq!((r.len(), r[0].kills_per_hour.round(), r[0].pokemon_level), (1, 360.0, Some(350.0)));
        c.history.records.remove(1);
        assert_eq!((c.resumo()[0].kills_per_hour.round(), c.resumo()[0].pokemon_level), (90.0, None), "de versão antiga");
    }

    /// A conta com o quadro da sessão fechado: só o nível e a barra de XP do treinador.
    fn sem_sessao(xp: f64, lugar: &str) -> SlotTelemetry {
        let mut t = parse_hud_snapshot(1, "", &format!("conta\nNv 407\n{lugar}\nTyranitar Nv 350\npoder 12.345\n"));
        let level = (1..).take_while(|l| total_xp(f64::from(*l)) <= xp).last().unwrap();
        let (from, to) = (total_xp(f64::from(level)), total_xp(f64::from(level) + 1.0));
        t.level = level.to_string();
        // O jogo mostra só duas casas: "45,12%".
        t.trainer_progress = Some(((xp - from) / (to - from) * 10_000.0).floor() / 10_000.0);
        t.xp_bonus = Some(XpBonus { trainer: 348.3, pokemon: 348.3 });
        t
    }

    #[test]
    fn mede_pelo_xp_do_treinador_com_a_sessao_fechada() {
        let (mut meter, mut history, start) = (HuntMeter::default(), History::default(), Instant::now());
        let por_abate = xp_per_kill(290) * 4.483;
        let mut xp = total_xp(407.0) + 7_777.0;
        let mut le = |secs: u64, xp: f64, lugar: &str| {
            let sample = meter.on_telemetry(&sem_sessao(xp, lugar), start + Duration::from_secs(secs));
            sample.into_iter().for_each(|s| history.add(s, DAY));
            history.summary("conta", DAY).first().cloned()
        };
        let larvitar = "Larvitar · nível 290";
        le(0, xp, larvitar);
        // Dois abates a cada 10 segundos, passando por vários níveis.
        for i in 1..=180 {
            xp += 2.0 * por_abate;
            le(i * 10, xp, larvitar);
        }
        let h = le(1_800, xp, larvitar).unwrap();
        assert!((h.kills_per_hour - 720.0).abs() < 2.5, "{h:?}");
        assert!((h.xp_per_hour / (720.0 * por_abate) - 1.0).abs() < 0.005, "{h:?}");
        assert_eq!((h.source, h.coins_per_hour), ("measured", None));
        // Cair custa XP e tempo, e os abates de depois contam normalmente.
        le(1_810, xp, "Centro Pokemon · Cerulean");
        xp -= 50.0 * por_abate;
        le(1_850, xp, larvitar);
        let h = le(1_860, xp + 2.0 * por_abate, larvitar).unwrap();
        assert!((h.exits, h.secs) == (1, 1_860.0) && (h.kills_per_hour - 362.0 * 3_600.0 / 1_860.0).abs() < 4.0, "{h:?}");
        // Um prêmio de XP não é abate.
        le(1_870, xp + 300.0 * por_abate, larvitar);
        let depois = le(1_880, xp + 302.0 * por_abate, larvitar).unwrap();
        assert!((depois.kills_per_hour - h.kills_per_hour).abs() < 4.0, "{depois:?}");
    }

    #[test]
    fn abrir_a_sessao_no_meio_nao_estraga_a_medida() {
        let mut c = Conta::em("Larvitar · nível 290");
        c.le(0);
        c.caca(5, 1_000, 10);
        c.now += Duration::from_secs(10);
        assert!(c.meter.on_telemetry(&sem_sessao(total_xp(407.0), "Larvitar · nível 290"), c.now).is_none());
        c.caca(5, 1_000, 10);
        let r = c.resumo();
        assert_eq!((r[0].secs, r[0].coins_per_hour.unwrap().round()), (590.0, 3_600.0));
    }
}
