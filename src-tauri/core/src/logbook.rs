//! Registro do HxH: o previsto e o real lado a lado, para achar onde o cálculo se afasta do jogo.
//!
//! Cada linha resume uns 5 minutos de caça de uma conta, com tudo o que entrou no cálculo. Cada fórmula ou
//! dado do jogo que o app usa tem uma coluna com o calculado e outra com o que o jogo mostrou. O rendimento
//! tem três previsões: a fórmula pura, só com o cartão do Pokemon; o que o HxH dizia quando a conta chegou na
//! hunt; e o que ele dizia no começo do trecho, já corrigido pelas medidas.
//!
//! Aproveita as leituras que o app já faz. Nome de treinador e apelido de Pokemon ficam de fora.
use crate::captures::nota_from_total_iv;
use crate::faints::{count_lines, LogLine};
use crate::forecast::{gold_per_kill, is_shielded, species, total_xp, type_name, xp_per_kill, Fighter, Ground, PerStat, Species, Split, Type, WALK_SECS};
use crate::hunts::{game_day, History, Levels, Sample, Situation};
use crate::parser::{ActivePokemon, Place, SlotTelemetry};
use crate::planner::{Leg, Outlook};
use regex::Regex;
use std::sync::OnceLock;

const ROW_SECS: f64 = 300.0;
/// Sem abates por tanto tempo, a conta saiu da hunt: fecha a linha com o que tem.
const STALE_SECS: i64 = 300;
/// Entre dois abates com mais tempo que isto, a conta parou de caçar.
const MAX_BETWEEN_KILLS_MS: i64 = 60_000;

const COLUMNS: [&str; 87] = [
    "versao", "inicio", "fim", "conta", "hunt", "hunt_nivel", "selvagens_diferentes",
    "pokemon", "p", "iv", "q", "shiny", "lendario", "refino", "iv_por_atributo", "refino_por_atributo", "desmoralizado", "z_move", "z_do_inicial", "golpe_de_area",
    "bonus_xp_treinador", "bonus_xp_pokemon", "tipo_do_dia",
    "treinador_nivel_inicio", "treinador_nivel_fim", "pokemon_nivel_inicio", "pokemon_nivel_fim", "pokemon_nivel_fim_previsto",
    "segundos", "abates", "xp", "coins", "abates_lidos_em",
    // Rendimento por hora.
    "real_abates_h", "real_xp_h", "real_coins_h",
    // O "/h" que o jogo mostra, da sessão inteira: pode misturar hunts.
    "sessao_do_jogo_abates_h", "sessao_do_jogo_xp_h",
    "formula_abates_h", "formula_xp_h",
    "chegada_abates_h", "chegada_xp_h", "chegada_coins_h", "chegada_pokemon_nivel", "chegada_abates_ja_medidos",
    "hxh_abates_h", "hxh_xp_h", "hxh_coins_h", "hxh_pokemon_nivel", "hxh_abates_ja_medidos",
    // Cada abate, pelas linhas que o jogo escreve.
    "abates_no_registro_do_jogo",
    "xp_abate_treinador_formula", "xp_abate_treinador_real", "xp_abate_pokemon_formula", "xp_abate_pokemon_real",
    "ouro_abate_formula", "ouro_abate_real",
    "segundos_abate_formula", "segundos_andando_formula", "segundos_luta_formula",
    "segundos_abate_real_mais_rapidos", "segundos_abate_real_mediana", "segundos_abate_real_mais_lentos",
    // O cartão do Pokemon.
    "hp_cheio_formula", "hp_cheio_real", "xp_do_nivel_formula", "xp_do_nivel_real", "n_formula", "n_real",
    "shield_calculado", "shield_real",
    // O quanto ele apanha.
    "hp_perdido_por_abate_formula", "maior_golpe_formula_pct", "menor_hp_visto_pct",
    "pocoes", "quedas", "time_caiu", "revives", "voltas_do_centro", "xp_perdido_em_quedas",
    // A troca que o HxH previa no começo do trecho.
    "hxh_recomendava", "troca_hunt", "troca_hunt_nivel", "troca_pokemon_nivel", "troca_em_segundos", "troca_xp_h", "troca_treinador_nivel",
];

/// Primeira linha do arquivo. Se as colunas mudarem em outra versão, o app começa outro arquivo.
pub fn header() -> String {
    COLUMNS.join(";")
}

/// O que o HxH dizia da hunt em que a conta está.
#[derive(Debug, Clone, PartialEq)]
struct Promise {
    hunt: (String, u32),
    pokemon: String,
    pokemon_level: u32,
    kills_h: f64,
    xp_h: f64,
    coins_h: Option<f64>,
    /// Abates já medidos ali, por esta conta ou por outra com o mesmo Pokemon; com 0, é previsão pura.
    known_kills: u64,
    advice: String,
    next: Option<Leg>,
}

impl Promise {
    fn read(o: &Outlook) -> Option<Self> {
        let hunt = o.hunt.clone()?;
        let here = o.ranking.iter().find(|h| h.hunt == hunt.0 && h.level == hunt.1)?;
        Some(Promise {
            pokemon: o.pokemon.clone(),
            pokemon_level: o.pokemon_level,
            kills_h: here.kills_per_hour,
            xp_h: here.xp_per_hour,
            coins_h: here.coins_per_hour,
            known_kills: here.known_kills,
            advice: o.advice.target.clone().unwrap_or_else(|| "ficar".into()),
            next: o.route.first().cloned(),
            hunt,
        })
    }

    fn is_about(&self, hunt: &(String, u32), pokemon: &str) -> bool {
        self.hunt == *hunt && self.pokemon == pokemon
    }
}

/// O que muda o rendimento. Se algo daqui muda, começa outra linha.
#[derive(Debug, Clone, PartialEq)]
struct Conditions {
    hunt: (String, u32),
    /// Sem o que muda a cada nível.
    active: ActivePokemon,
    trainer_bonus: f64,
    pokemon_bonus: Option<f64>,
    day_type: Option<Type>,
    shielded: bool,
    session_open: bool,
}

/// O que o jogo contou, abate por abate, no registro da hunt.
#[derive(Debug, Clone, Default)]
struct Events {
    hunt: (String, u32),
    kills: u32,
    trainer_xp: u64,
    pokemon_xp: u64,
    gold: u64,
    /// Segundos entre um abate e o seguinte.
    gaps: Vec<f64>,
    last_kill_at: Option<i64>,
    potions: u32,
    falls: [u32; 3],
    lost_xp: u64,
    lowest_hp: Option<f64>,
}

impl Events {
    fn read(&mut self, lines: &[LogLine]) {
        static RE_KILL: OnceLock<Regex> = OnceLock::new();
        static RE_LOST: OnceLock<Regex> = OnceLock::new();
        // As frases do jogo em português, inglês e espanhol.
        let re_kill = RE_KILL.get_or_init(|| {
            Regex::new(r"(?:derrotado|defeated)! \+([\d.,]+) (?:xp treinador|trainer xp|xp entrenador), \+([\d.,]+) (?:xp pokemon|pokemon xp), \+([\d.,]+) (?:ouro|gold|oro)").unwrap()
        });
        let re_lost = RE_LOST.get_or_init(|| Regex::new(r"^(?:perdeu|lost|perdiste) ([\d.,]+) (?:XP de|trainer XP)").unwrap());
        let whole = |n: &str| n.chars().filter(char::is_ascii_digit).collect::<String>().parse::<u64>().unwrap_or(0);
        for line in lines {
            if let Some(c) = re_kill.captures(&line.text) {
                self.kills += 1;
                self.trainer_xp += whole(&c[1]);
                self.pokemon_xp += whole(&c[2]);
                self.gold += whole(&c[3]);
                let gap = self.last_kill_at.replace(line.at).map(|before| line.at - before);
                self.gaps.extend(gap.filter(|ms| (0..MAX_BETWEEN_KILLS_MS).contains(ms)).map(|ms| ms as f64 / 1000.0));
            } else if let Some(c) = re_lost.captures(&line.text) {
                self.lost_xp += whole(&c[1]);
            } else if ["poção usada", "potion used", "poción usada"].iter().any(|p| line.text.starts_with(p)) {
                self.potions += 1;
            }
        }
        for (total, new) in self.falls.iter_mut().zip(count_lines(lines)) {
            *total += new;
        }
    }

    fn per_kill(&self, total: u64) -> Option<f64> {
        (self.kills > 0).then(|| total as f64 / f64::from(self.kills))
    }

    /// Tempo que esta parte dos abates não passou.
    fn gap(&self, share: f64) -> Option<f64> {
        let mut gaps = self.gaps.clone();
        gaps.sort_by(f64::total_cmp);
        gaps.get(((gaps.len().max(1) - 1) as f64 * share).round() as usize).copied()
    }
}

/// O que o cartão mostrava na última leitura do trecho, e em que nível.
#[derive(Debug, Clone, Copy, Default)]
struct Shown {
    level: u32,
    trainer_level: u32,
    max_hp: Option<u64>,
    level_xp: Option<u64>,
    shielded: Option<bool>,
    /// Abates e XP por hora da sessão do jogo, quando o quadro dela está aberto.
    session: Option<(u64, u64)>,
}

/// Um trecho de caça que vai virar uma linha.
pub struct Stretch {
    conditions: Conditions,
    wild: Vec<&'static Species>,
    events: Events,
    shown: Shown,
    start: i64,
    end: i64,
    from: Levels,
    to: Levels,
    secs: f64,
    kills: u64,
    xp: u64,
    coins: i64,
    exits: u32,
    arrival: Option<Promise>,
    promise: Option<Promise>,
}

/// Junta as leituras de uma conta.
#[derive(Default)]
pub struct Logbook {
    open: Option<Stretch>,
    arrival: Option<Promise>,
    latest: Option<Promise>,
    events: Events,
}

impl Logbook {
    pub fn on_outlook(&mut self, outlook: &Outlook) {
        // Fora das hunts, como em uma ida ao Centro, a promessa da chegada continua valendo.
        let Some(new) = Promise::read(outlook) else { return };
        if !self.arrival.as_ref().is_some_and(|p| p.is_about(&new.hunt, &new.pokemon)) {
            self.arrival = Some(new.clone());
        }
        self.latest = Some(new);
    }

    /// Chamar em toda leitura. Devolve um trecho quando ele fecha.
    pub fn on_reading(&mut self, t: &SlotTelemetry, sample: Option<&Sample>, lines: &[LogLine], now: &Situation, history: &History, unix_secs: i64) -> Option<Stretch> {
        let mut left = None;
        if let Place::Hunt { name, level } = &t.place {
            if (&self.events.hunt.0, self.events.hunt.1) != (name, *level) {
                // As linhas desta leitura podem ser das duas hunts, então não entram em nenhuma.
                left = self.close();
                self.events = Events { hunt: (name.clone(), *level), ..Events::default() };
            } else {
                self.events.read(lines);
            }
        } else if t.place == Place::Center {
            self.events.read(lines);
        }
        if let Some((hp, max)) = t.hp.filter(|_| t.place != Place::Center) {
            let share = hp as f64 / max as f64;
            self.events.lowest_hp = Some(self.events.lowest_hp.map_or(share, |low| low.min(share)));
        }
        let Some(sample) = sample else {
            let stale = self.open.as_ref().is_some_and(|s| unix_secs - s.end >= STALE_SECS);
            return left.or_else(|| if stale { self.close() } else { None });
        };
        let hunt = (sample.spot.hunt.clone(), sample.spot.level);
        // Quem voltou a campo depois de uma queda pode ser outro, mas a medida ainda é de quem caiu.
        let conditions = (now.active.name == sample.spot.pokemon).then(|| Conditions {
            hunt: hunt.clone(),
            active: ActivePokemon { level: 0, progress: 0.0, ..now.active.clone() },
            trainer_bonus: sample.xp_bonus,
            pokemon_bonus: now.xp_bonus.map(|b| b.pokemon),
            day_type: history.day_types.get(&game_day(unix_secs)).copied(),
            shielded: now.shielded,
            session_open: sample.coins.is_some(),
        });
        let same = self.open.as_ref().is_some_and(|s| match &conditions {
            Some(c) => s.conditions == *c,
            None => s.conditions.hunt == hunt && s.conditions.active.name == sample.spot.pokemon,
        });
        let mut done = if same { left } else { left.or_else(|| self.close()) };
        if self.open.is_none() {
            let about = |p: &Option<Promise>| p.clone().filter(|p| p.is_about(&hunt, &sample.spot.pokemon));
            self.open = conditions.map(|conditions| Stretch {
                wild: history.wild(&hunt.0),
                events: Events::default(),
                shown: Shown::default(),
                start: unix_secs - sample.secs as i64,
                end: unix_secs,
                from: sample.from,
                to: sample.to,
                secs: 0.0, kills: 0, xp: 0, coins: 0, exits: 0,
                arrival: about(&self.arrival),
                promise: about(&self.latest),
                conditions,
            });
        }
        let open = self.open.as_mut()?;
        open.end = unix_secs;
        if now.active.name == open.conditions.active.name {
            open.shown = Shown { level: now.active.level, trainer_level: now.trainer_level, max_hp: t.hp.map(|h| h.1), level_xp: t.level_xp, shielded: t.shielded,
                session: t.xp_visible.then_some((t.kills_per_hour, t.xp_per_hour)) };
        }
        open.to = sample.to;
        open.secs += sample.secs;
        open.kills += sample.kills;
        open.xp += sample.xp;
        open.coins += sample.coins.unwrap_or(0);
        open.exits += u32::from(sample.away);
        if done.is_none() && open.secs >= ROW_SECS {
            done = self.close();
        }
        done
    }

    /// Fecha o trecho em andamento, para ele não se perder.
    pub fn close(&mut self) -> Option<Stretch> {
        let stretch = self.open.take()?;
        let next = Events { hunt: self.events.hunt.clone(), last_kill_at: self.events.last_kill_at, ..Events::default() };
        Some(Stretch { events: std::mem::replace(&mut self.events, next), ..stretch })
    }
}

/// Número com vírgula, como o Excel em português espera.
fn number(n: f64, digits: usize) -> String {
    format!("{n:.digits$}").replace('.', ",")
}

fn optional(n: Option<f64>, digits: usize) -> String {
    n.map_or_else(String::new, |n| number(n, digits))
}

fn yes(b: bool) -> String {
    if b { "sim" } else { "nao" }.into()
}

/// Nenhum texto da página pode criar outra coluna, outra linha ou uma fórmula na planilha.
pub(crate) fn text(s: &str) -> String {
    let clean: String = s.chars().filter(|c| !c.is_control() && !matches!(c, ';' | '"')).collect();
    clean.trim_start_matches(['=', '+', '-', '@', ' ']).to_string()
}

impl Stretch {
    /// O Pokemon como o cartão o descreve, sem nenhuma correção.
    fn fighter(&self, level: f64) -> Option<Fighter> {
        let active = &self.conditions.active;
        let me = species(&active.species).or_else(|| species(&active.name))?.clone();
        let me = match active.z_move {
            Some(z) => me.with_z_move(z),
            None => me,
        };
        Some(Fighter::from_card(me, level, active.card?))
    }

    /// Nível em que o Pokemon terminaria o trecho com o XP/h que o HxH dizia.
    fn expected_level(&self) -> Option<f64> {
        let c = &self.conditions;
        let bonus = (1.0 + c.pokemon_bonus? / 100.0) / (1.0 + c.trainer_bonus / 100.0);
        let goal = total_xp(self.from.pokemon) + self.promise.as_ref()?.xp_h * bonus * self.secs / 3600.0;
        let (mut low, mut high) = (self.from.pokemon, self.from.pokemon * 2.0 + 100.0);
        for _ in 0..40 {
            let middle = (low + high) / 2.0;
            if total_xp(middle) < goal { low = middle } else { high = middle }
        }
        Some(high)
    }

    /// A linha do arquivo. `when` escreve um horário. Simula a luta, então não chamar na leitura da página.
    pub fn row(&self, version: &str, account: u8, when: impl Fn(i64) -> String) -> String {
        let c = &self.conditions;
        let a = &c.active;
        let per_hour = |n: f64| if self.secs > 0.0 { n * 3600.0 / self.secs } else { 0.0 };
        // O nome próprio do Pokemon é da pessoa: vai só a espécie.
        let pokemon = [&a.species, &a.name].into_iter().find(|n| species(n).is_some()).map_or("nome próprio", |n| n.as_str());
        let pokemon = text(pokemon.trim_start_matches(|ch: char| !ch.is_alphanumeric()));
        let seal = |read: fn(&crate::parser::Seals) -> f64, digits| optional(a.seals.as_ref().map(read), digits);
        // Na ordem do jogo: hp, atk, def, spAtk, spDef e speed. Vazio enquanto o app só sabe a soma.
        let split = a.card.and_then(|c| c.split());
        let per_stat = |read: fn(Split) -> PerStat| split.map_or_else(String::new, |s| read(s).map(|n| n.to_string()).join(" "));
        let (hunt_level, shown, events) = (c.hunt.1, &self.shown, &self.events);
        let ground = Ground { wild: self.wild.clone(), level: hunt_level, day_type: c.day_type, shielded: c.shielded };
        let fighter = self.fighter((self.from.pokemon + self.to.pokemon) / 2.0);
        let formula = fighter.as_ref().map(|f| f.kills_per_hour(&ground)).filter(|k| *k > 0.0);
        let toll = fighter.as_ref().zip(formula).map(|(f, kills)| f.toll(&ground, kills));
        let trainer_xp = xp_per_kill(hunt_level) * (1.0 + c.trainer_bonus / 100.0);
        let pokemon_xp = c.pokemon_bonus.map(|b| xp_per_kill(hunt_level) * (1.0 + b / 100.0));
        let max_hp = self.fighter(f64::from(shown.level)).map(|f| f.max_hp(c.day_type));
        let n = a.seals.filter(|s| !s.legendary).and_then(|s| nota_from_total_iv(&pokemon, s.total_iv, s.quality, s.potency as u32, s.shiny));
        let level_xp = total_xp(f64::from(shown.level) + 1.0) - total_xp(f64::from(shown.level));
        let coins = |n: f64| if c.session_open { number(n, 0) } else { String::new() };
        let promised = |p: &Option<Promise>| match p {
            Some(p) => [number(p.kills_h, 1), number(p.xp_h, 0), optional(p.coins_h, 0), p.pokemon_level.to_string(), p.known_kills.to_string()],
            None => Default::default(),
        };
        let [arrival_kills, arrival_xp, arrival_coins, arrival_level, arrival_known] = promised(&self.arrival);
        let [hxh_kills, hxh_xp, hxh_coins, hxh_level, hxh_known] = promised(&self.promise);
        let next = match self.promise.as_ref().and_then(|p| p.next.as_ref()) {
            Some(l) => [text(&l.hunt), l.level.to_string(), l.at_level.to_string(), number(l.secs, 0), number(l.xp_per_hour, 0),
                l.unlocks_at.map_or_else(String::new, |n| n.to_string())],
            None => Default::default(),
        };
        let [next_hunt, next_hunt_level, next_at, next_secs, next_xp, next_unlock] = next;
        let fields: [String; COLUMNS.len()] = [
            version.into(), when(self.start), when(self.end), account.to_string(), text(&c.hunt.0), hunt_level.to_string(), self.wild.len().to_string(),
            pokemon.clone(), seal(|s| s.potency as f64, 0), seal(|s| s.total_iv, 0), seal(|s| s.quality, 3),
            a.seals.map_or_else(String::new, |s| yes(s.shiny)), a.seals.map_or_else(String::new, |s| yes(s.legendary)),
            a.refine.to_string(), per_stat(|s| s.ivs), per_stat(|s| s.refine), yes(a.demoralized),
            a.z_move.map_or("", |z| type_name(z.kind)).into(), yes(a.z_move.is_some_and(|z| z.starter)), yes(a.area_move),
            number(c.trainer_bonus, 1), optional(c.pokemon_bonus, 1), c.day_type.map_or("", type_name).into(),
            number(self.from.trainer, 4), number(self.to.trainer, 4), number(self.from.pokemon, 4), number(self.to.pokemon, 4), optional(self.expected_level(), 4),
            number(self.secs, 0), self.kills.to_string(), self.xp.to_string(), coins(self.coins as f64),
            if c.session_open { "sessao" } else { "barra_de_xp" }.into(),
            number(per_hour(self.kills as f64), 1), number(per_hour(self.xp as f64), 0), coins(per_hour(self.coins as f64)),
            optional(shown.session.map(|s| s.0 as f64), 0), optional(shown.session.map(|s| s.1 as f64), 0),
            optional(formula, 1), optional(formula.map(|k| k * trainer_xp), 0),
            arrival_kills, arrival_xp, arrival_coins, arrival_level, arrival_known,
            hxh_kills, hxh_xp, hxh_coins, hxh_level, hxh_known,
            events.kills.to_string(),
            number(trainer_xp, 0), optional(events.per_kill(events.trainer_xp), 0), optional(pokemon_xp, 0), optional(events.per_kill(events.pokemon_xp), 0),
            number(gold_per_kill(hunt_level), 0), optional(events.per_kill(events.gold), 0),
            optional(formula.map(|k| 3600.0 / k), 2), number(WALK_SECS, 2), optional(formula.map(|k| (3600.0 / k - WALK_SECS).max(0.0)), 2),
            optional(events.gap(0.1), 2), optional(events.gap(0.5), 2), optional(events.gap(0.9), 2),
            optional(max_hp, 0), optional(shown.max_hp.map(|n| n as f64), 0), number(level_xp, 0), optional(shown.level_xp.map(|n| n as f64), 0),
            optional(n, 3), optional(a.seals.and_then(|s| s.score), 3),
            yes(is_shielded(shown.trainer_level)), shown.shielded.map_or_else(String::new, yes),
            optional(toll.map(|t| t.hp_per_kill), 0), optional(toll.map(|t| t.worst_hit * 100.0), 1), optional(events.lowest_hp.map(|h| h * 100.0), 1),
            events.potions.to_string(), events.falls[0].to_string(), events.falls[1].to_string(), events.falls[2].to_string(), self.exits.to_string(), events.lost_xp.to_string(),
            self.promise.as_ref().map_or_else(String::new, |p| text(&p.advice)),
            next_hunt, next_hunt_level, next_at, next_secs, next_xp, next_unlock,
        ];
        fields.join(";")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hunts::HuntMeter;
    use crate::parser::{parse_page, Page, PageCard, PageDay, PageSheet};
    use crate::planner::Planner;
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    const AGORA: i64 = 1_798_804_800;

    /// Uma conta lida do mesmo jeito que o app lê, com o Pokemon de apelido "Trovão".
    struct Conta {
        start: Instant,
        secs: i64,
        page: Page,
        xp: f64,
        kills: u64,
        meter: HuntMeter,
        history: History,
        planner: Planner,
        book: Logbook,
        rows: Vec<String>,
    }

    impl Conta {
        fn nova() -> Self {
            let page = Page {
                place: "Larvitar · nível 290".into(),
                trainer: "nick_secreto".into(),
                trainer_level: "564".into(),
                trainer_xp: "10,00%".into(),
                sheet: Some(PageSheet {
                    id: "#77".into(), ivs: vec!["IV 27".into(); 6], refine: vec![("hp".into(), "·".into()), ("atk".into(), "+5".into())],
                }),
                card: Some(PageCard {
                    id: "77".into(), name: "Trovão +5".into(), hint: "Blastoise".into(), level: "Nv 562".into(), types: vec!["ÁGUA".into()],
                    badges: "P2IV 162Q 1,600N 3,704".into(), xp: "1 / 2 xp".into(), hp: "30000 / 40000".into(), ..Default::default()
                }),
                day: Some(PageDay { kind: "POISON".into(), shield: true }),
                ..Default::default()
            };
            Conta {
                start: Instant::now(), secs: 0, page, xp: 0.0, kills: 0, meter: HuntMeter::default(), history: History::default(),
                planner: Planner::default(), book: Logbook::default(), rows: Vec::new(),
            }
        }

        fn le(&mut self, secs: i64, lines: &[&str]) {
            let at = (AGORA + self.secs) * 1000;
            let lines = lines.iter().map(|l| LogLine { at, text: l.to_string() }).collect();
            self.le_linhas(secs, lines);
        }

        fn le_linhas(&mut self, secs: i64, lines: Vec<LogLine>) {
            self.secs += secs;
            self.page.body = format!(
                "nick_secreto\nNv 564\nSESSÃO\nXP\n+348,3%\n1:00\nXP TREINADOR\n{}\n98.765/h\nLUCRO LÍQUIDO\n-{}\n1/h\nABATES\n{}\n700/h\n",
                self.xp as u64, self.kills * 7, self.kills
            );
            let mut t = parse_page(1, &self.page);
            self.history.complete(&mut t.active, self.page.sheet.as_ref(), "");
            let day = game_day(AGORA);
            t.day_type.into_iter().for_each(|d| { self.history.learn_day_type(day, d); });
            let sample = self.meter.on_telemetry(&t, self.start + Duration::from_secs(self.secs as u64));
            let now = self.meter.situation().unwrap().clone();
            let done = self.book.on_reading(&t, sample.as_ref(), &lines, &now, &self.history, AGORA + self.secs);
            self.guarda(done);
            sample.into_iter().for_each(|s| self.history.add(s, day));
            self.book.on_outlook(&self.planner.outlook(&self.history, &now, AGORA + self.secs));
        }

        fn caca(&mut self, leituras: u32) {
            for _ in 0..leituras {
                self.kills += 2;
                self.xp += 2.0 * 30_000.0 * 4.483;
                let at = (AGORA + self.secs) * 1000;
                let text = "Larvitar derrotado! +137.970 xp treinador, +137.970 xp pokemon, +120 ouro (+12 do bônus de loot) · Small Stone×1";
                // Um abate demora 4 segundos e o outro, 6.
                self.le_linhas(10, [4_000, 10_000].map(|ms| LogLine { at: at + ms, text: text.into() }).to_vec());
            }
        }

        fn guarda(&mut self, done: Option<Stretch>) {
            self.rows.extend(done.map(|s| s.row("0.1.7", 2, |secs| (secs - AGORA).to_string())));
        }

        fn linha(&self, i: usize) -> HashMap<&str, &str> {
            let fields: Vec<&str> = self.rows[i].split(';').collect();
            assert_eq!(fields.len(), COLUMNS.len());
            COLUMNS.into_iter().zip(fields).collect()
        }
    }

    fn valor(s: &str) -> f64 {
        s.replace(',', ".").parse().unwrap_or_else(|_| panic!("não é número: {s:?}"))
    }

    #[test]
    fn previsto_e_real_ficam_na_mesma_linha() {
        let mut c = Conta::nova();
        c.le(0, &[]);
        c.caca(30);
        assert_eq!(c.rows.len(), 1, "uma linha a cada 5 minutos");
        let l = c.linha(0);
        assert_eq!((l["inicio"], l["fim"], l["segundos"], l["abates"]), ("0", "300", "300", "60"));
        assert_eq!((l["conta"], l["hunt"], l["hunt_nivel"], l["pokemon"]), ("2", "Larvitar", "290", "Blastoise"));
        assert_eq!((l["p"], l["iv"], l["q"], l["n_real"], l["refino"]), ("2", "162", "1,600", "3,704", "5"));
        assert_eq!((l["iv_por_atributo"], l["refino_por_atributo"]), ("27 27 27 27 27 27", "0 5 0 0 0 0"));
        assert_eq!((l["tipo_do_dia"], l["shield_real"], l["bonus_xp_treinador"]), ("Veneno", "sim", "348,3"));
        assert_eq!((l["real_abates_h"], l["real_coins_h"], l["abates_lidos_em"]), ("720,0", "-5040", "sessao"));
        assert_eq!((l["sessao_do_jogo_abates_h"], l["sessao_do_jogo_xp_h"]), ("700", "98765"));
        assert_eq!((l["pokemon_nivel_inicio"], l["treinador_nivel_fim"]), ("562,5000", "564,1000"));
        // O que o jogo conta de cada abate, ao lado da fórmula de cada coisa.
        assert_eq!((l["abates_no_registro_do_jogo"], l["xp_abate_treinador_real"], l["xp_abate_treinador_formula"]), ("60", "137970", "137969"));
        assert_eq!((l["ouro_abate_real"], l["ouro_abate_formula"]), ("120", "1085"));
        assert_eq!((l["segundos_abate_real_mais_rapidos"], l["segundos_abate_real_mais_lentos"]), ("4,00", "6,00"));
        assert_eq!((l["xp_do_nivel_real"], l["hp_cheio_real"], l["menor_hp_visto_pct"]), ("2", "40000", "75,0"));
        assert_eq!(l["xp_do_nivel_formula"], (50 * (562_i64 * 562 - 3 * 562 + 4)).to_string());
        assert!(valor(l["hp_cheio_formula"]) > 0.0 && valor(l["n_formula"]) > 0.0 && valor(l["pokemon_nivel_fim_previsto"]) > 562.5, "{l:?}");
        // Na chegada nada tinha sido medido: a promessa é a fórmula pura.
        assert_eq!(l["chegada_abates_ja_medidos"], "0");
        assert!((valor(l["chegada_abates_h"]) / valor(l["formula_abates_h"]) - 1.0).abs() < 0.03, "{l:?}");
        assert!(!c.rows[0].contains("nick_secreto") && !c.rows[0].contains("Trovão"), "{}", c.rows[0]);
    }

    #[test]
    fn a_promessa_da_chegada_nao_muda_com_o_que_foi_medido() {
        let mut c = Conta::nova();
        c.le(0, &[]);
        c.caca(90);
        let (a, b) = (c.linha(0), c.linha(2));
        assert_eq!(a["chegada_xp_h"], b["chegada_xp_h"]);
        assert_eq!(b["hxh_abates_ja_medidos"], "120");
        // O HxH já aprendeu com a medida, e a fórmula pura continua igual.
        let erro = |l: &HashMap<&str, &str>, previsto| (valor(l[previsto]) / valor(l["real_abates_h"]) - 1.0).abs();
        assert!(erro(&b, "hxh_abates_h") < erro(&b, "chegada_abates_h"), "{b:?}");
        assert_eq!(a["formula_abates_h"], b["formula_abates_h"]);
    }

    #[test]
    fn mudar_de_hunt_ou_de_bonus_comeca_outra_linha() {
        let mut c = Conta::nova();
        c.le(0, &[]);
        c.caca(10);
        c.page.place = "Pupitar · nível 380".into();
        c.le(10, &[]);
        c.le(10, &["seu pokemon desmaiou", "revive usado"]);
        c.caca(30);
        assert_eq!(c.rows.len(), 2);
        let (a, b) = (c.linha(0), c.linha(1));
        assert_eq!((a["hunt"], a["segundos"]), ("Larvitar", "100"));
        assert_eq!((b["hunt"], b["chegada_abates_ja_medidos"]), ("Pupitar", "0"));
        assert_ne!(a["chegada_xp_h"], b["chegada_xp_h"]);
        // Parada há 5 minutos, a linha fecha sozinha.
        c.caca(3);
        for _ in 0..40 {
            c.le(10, &[]);
        }
        assert_eq!((c.rows.len(), c.linha(2)["segundos"]), (3, "40"));
    }

    #[test]
    fn quedas_entram_no_trecho() {
        let mut c = Conta::nova();
        c.le(0, &[]);
        c.caca(5);
        c.le(10, &["seu pokemon desmaiou", "perdeu 1.234.567 XP de treinador", "revive usado", "poção usada"]);
        c.caca(5);
        let done = c.book.close();
        c.guarda(done);
        let l = c.linha(0);
        assert_eq!((l["quedas"], l["time_caiu"], l["revives"], l["segundos"]), ("1", "0", "1", "110"));
        assert_eq!((l["pocoes"], l["xp_perdido_em_quedas"]), ("1", "1234567"));
        assert!(c.book.close().is_none());
    }

    #[test]
    fn texto_da_pagina_nao_vira_coluna_nem_formula() {
        assert_eq!(text("=1+1;\"a\"\nb"), "1+1ab");
    }

    /// `cargo test --release -p pokeidle-core peso -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn peso() {
        let mut c = Conta::nova();
        c.le(0, &[]);
        c.caca(5);
        let s = c.book.close().unwrap();
        let t = Instant::now();
        let n = 200;
        let bytes: usize = (0..n).map(|_| s.row("0.1.7", 1, |_| "2027-01-01 02:15:00".into()).len() + 1).sum();
        println!("linha: {} bytes, {:?}; por dia com 4 contas: {} KB", bytes / n, t.elapsed() / n as u32, bytes / n * 4 * 288 / 1024);
    }
}
