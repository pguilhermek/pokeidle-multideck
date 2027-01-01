//! HxH: qual hunt rende mais XP agora e em que nível vale trocar.
//!
//! O planejador calcula o rendimento de cada hunt para o Pokemon em campo, neste nível e nos próximos, e
//! corrige a conta com o que a própria conta já mediu. A troca é no nível em que outra hunt passa a render
//! mais XP/h do que a atual.
use crate::forecast::{coins_per_kill, species, total_xp, unnamed, xp_per_kill, Fighter, Ground, Toll, Type, WALK_SECS};
use crate::hunts::{area_name, build_of, game_day, secs_left_today, History, HuntSummary, Record, Situation, KEEP_DAYS};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// Erro típico do cálculo feito com o cartão. Em 12 medidas de contas de verdade foi de 4%, com 9% no pior
/// caso.
const CARD_ERROR: f64 = 0.05;
/// Quanto o acerto do cálculo em uma hunt muda com o nível do Pokemon: 1% a cada 5% de nível. No registro de
/// uma noite inteira, duas contas com o mesmo Pokemon ficaram 4% uma da outra com 12% de nível entre elas.
const LEVEL_ERROR: f64 = 0.2;
/// Parte do erro que se repete em todas as hunts de uma conta, como a demora para andar e recarregar.
const SHARED_ERROR: f64 = 0.03;
/// O mesmo quando a força sai de uma medida, e não do cartão.
const MEASURE_ERROR: f64 = 0.09;
/// Uma margem de 90% de confiança tem este tanto de erros típicos.
const CONFIDENCE: f64 = 1.65;
/// Diferença entre o cartão e a medida que mostra que o cartão não conta tudo, como o disco de área.
const CARD_TRUST: f64 = 0.15;
/// Vantagem em XP/h a partir da qual vale trocar: o bastante para a recomendação não ir e voltar.
const LEAD: f64 = 0.01;
/// Vantagem que a outra hunt precisa ter um pouco adiante. Duas hunts quase empatadas em todos os níveis não
/// pagam uma troca.
const LEAD_AHEAD: f64 = 0.02;
/// Neste ritmo quase todo selvagem cai no primeiro golpe, e a medida só mostra a força mínima do Pokemon.
const EASY_KILLS: f64 = 850.0;
/// Nenhuma hunt passa deste ritmo, que é o de só andar de um selvagem até o próximo.
const MAX_KILLS: f64 = 1_200.0;
/// A partir deste pedaço do HP em um golpe só, vale avisar que a outra hunt machuca.
const HARD_HIT: f64 = 0.15;
/// Gasto por HP que o Pokemon perde. As poções do Market curam perto de 1 HP por Coin.
const COINS_PER_HP: f64 = 1.0;
/// Outros gastos por abate, quase todos com pokebolas, quando ainda não há medida. Em 5 hunts de contas de
/// verdade, foram de 80 a 120.
const USUAL_EXPENSES: f64 = 100.0;
/// Hunts que aparecem na lista das melhores.
const LISTED: usize = 6;
/// Trocas que o caminho mostra.
const LISTED_LEGS: usize = 5;
/// O caminho olha até esta distância: depois disso os boosts e a tipagem do dia já mudaram demais.
const HORIZON_SECS: f64 = 3.0 * 86_400.0;
const HORIZON_LEVELS: u32 = 600;
/// Ao trocar, vale a hunt que vai render mais um pouco adiante, para não trocar de novo logo depois.
const LOOK_AHEAD: f64 = 1.03;
/// Distância entre os níveis em que a luta é simulada; no meio deles, vale a reta.
const LEVEL_STEP: f64 = 1.04;
/// Uma recomendação de troca só vira aviso depois de se manter por este tempo.
const STEADY_SECS: i64 = 60;
/// Com a troca a menos disto, a pessoa já pode se preparar.
const SOON_SECS: f64 = 600.0;

/// O que o painel mostra para uma conta.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Outlook {
    pub pokemon: String,
    pub pokemon_level: u32,
    /// Hunt em que a conta está, para achar a linha dela em `ranking`.
    pub hunt: Option<(String, u32)>,
    /// Bônus de XP usado na conta, em %.
    pub xp_bonus: f64,
    /// Segundos de cada abate que são só de andar até o próximo selvagem.
    pub walk_secs: f64,
    pub advice: Advice,
    /// As hunts que mais rendem agora, com a atual no meio delas.
    pub ranking: Vec<HuntSummary>,
    /// Próximas trocas, na ordem.
    pub route: Vec<Leg>,
    /// Previsto e medido na hunt atual.
    pub check: Option<Check>,
    /// Erro médio do previsto nas hunts que esta conta já mediu, em %, e em quantas.
    pub average_error: f64,
    pub checked_hunts: usize,
    /// A conta não sabe a tipagem de hoje, e o cálculo pode errar feio nas hunts desse tipo.
    pub missing_day_type: bool,
    /// O Pokemon tem o golpe de área, e só a medida mostra quanto ele ajuda.
    pub area_move: bool,
    /// O app não sabe quanto do IV ou do refino está em cada atributo: a ficha dele no jogo mostra.
    pub needs_sheet: bool,
}

/// Recomendação para a pessoa. O app só mostra: quem troca de hunt é ela, no jogo.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Advice {
    /// "wait" | "alone" | "stay" | "switch" | "test" | "go"
    pub action: &'static str,
    pub title: String,
    pub reason: String,
    /// Hunt para onde trocar agora.
    pub target: Option<String>,
}

/// Uma troca do caminho.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Leg {
    pub hunt: String,
    pub level: u32,
    /// Nível do Pokemon na hora da troca.
    pub at_level: u32,
    /// Nível que o treinador precisa ter, quando é ele que libera a hunt.
    pub unlocks_at: Option<u32>,
    /// Com a margem do cálculo, a troca pode ficar entre estes níveis.
    pub between: Option<(u32, u32)>,
    pub secs: f64,
    pub xp_per_hour: f64,
    pub coins_per_hour: f64,
    pub kills_per_hour: f64,
    pub margin: f64,
}

/// O previsto, sem usar a medida da própria hunt, ao lado do que ela rendeu de verdade desde os primeiros
/// abates.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    pub hunt: String,
    pub level: u32,
    /// Nível médio do Pokemon durante a medida. O previsto também é para ele.
    pub pokemon_level: f64,
    /// Tempo de caça da medida, de até uma hora.
    pub secs: f64,
    pub predicted_xp: f64,
    pub measured_xp: f64,
    pub measured_margin: f64,
    pub kills: u64,
    /// A medida já tem 3 hordas. Antes disso ela só pega diferenças grandes.
    pub ready: bool,
}

/// Aviso para mostrar uma vez.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub title: &'static str,
    pub text: String,
}

/// Hunt, nível, quantos selvagens ela tem, e a tipagem do dia com ou sem Shield do Novato, quando ela pesa.
type CurveKey = (String, u32, usize, Option<(Type, bool)>);

/// Uma hunt em um dia, com os ritmos já simulados.
struct Curve {
    ground: Ground,
    nodes: HashMap<i32, f64>,
}

impl Curve {
    fn node(&mut self, fighter: &Fighter, i: i32) -> f64 {
        let ground = &self.ground;
        *self.nodes.entry(i).or_insert_with(|| fighter.at_level(LEVEL_STEP.powi(i)).kills_per_hour(ground))
    }

    /// Abates por hora em um nível. Os pontos simulados são sempre os mesmos, para a troca não mudar de lugar
    /// a cada nível que o Pokemon sobe.
    fn kills(&mut self, fighter: &Fighter, level: f64) -> f64 {
        let x = level.ln() / LEVEL_STEP.ln();
        let i = x.floor() as i32;
        let n = [-1, 0, 1, 2].map(|d| self.node(fighter, i + d));
        // Quem precisa de golpes demais para um abate não caça ali.
        if n[1] <= 0.0 {
            return 0.0;
        }
        let smooth = |a: f64, b: f64, c: f64| if a > 0.0 { (a + 2.0 * b + c) / 4.0 } else { b };
        let (from, to) = (smooth(n[0], n[1], n[2]), smooth(n[1], n[2], n[3]));
        from + (to - from) * (x - f64::from(i))
    }
}

/// Uma hunt que a conta pode fazer, e o que se sabe dela.
struct Candidate {
    hunt: String,
    level: u32,
    /// Simulações dela no dia de hoje e em um dia comum. Vazio quando o app não sabe calcular a hunt.
    curves: Option<(usize, usize)>,
    /// O que foi medido, para quando não há cálculo.
    only_measured: Rate,
    coins_measured: f64,
    /// O que já se mediu nela, para corrigir o cálculo.
    notes: Vec<Note>,
    /// Já foi medida com 3 hordas ou mais.
    measured: bool,
    known_kills: u64,
    exits_today: u32,
}

impl Candidate {
    fn label(&self) -> String {
        format!("{} Nv {}", self.hunt, self.level)
    }

}

/// Uma medida ao lado do cálculo para as mesmas horas.
#[derive(Debug, Clone, Copy)]
struct Note {
    /// Nível do Pokemon na medida, em logaritmo.
    level: f64,
    /// Medido dividido pelo calculado, em logaritmo.
    ratio: f64,
    /// Erro típico da medida.
    noise: f64,
}

/// O que as medidas de uma hunt dizem sobre um nível do Pokemon: a razão e o quadrado do erro dela. Vale mais
/// a medida feita perto desse nível, seja desta conta ou de outra com um Pokemon igual.
fn at_level(notes: &[Note], level: f64) -> Option<(f64, f64)> {
    let (sum, weight) = notes.iter().fold((0.0, 0.0), |(sum, weight), n| {
        let w = 1.0 / (n.noise.powi(2) + (LEVEL_ERROR * (level.ln() - n.level)).powi(2)).max(1e-6);
        (sum + w * n.ratio, weight + w)
    });
    (weight > 0.0).then(|| (sum / weight, 1.0 / weight))
}

/// Como corrigir o cálculo com as medidas.
#[derive(Default)]
struct Correction {
    /// Quadrado do erro típico que é de cada hunt.
    own: f64,
    /// Erro típico que é do Pokemon, e por isso o mesmo em todas as hunts.
    common: f64,
    /// As medidas de cada hunt medida.
    notes: Vec<Vec<Note>>,
}

impl Correction {
    /// A parte do erro que é da conta inteira e aparece em todas as medidas dela, e o quadrado da dúvida.
    fn shared(&self, level: f64, skip: Option<usize>) -> (f64, f64) {
        let known = self.notes.iter().enumerate().filter(|(i, _)| Some(*i) != skip).filter_map(|(_, n)| at_level(n, level));
        let (sum, weight) = known.fold((0.0, self.common.powi(-2)), |(sum, weight), (ratio, noise)| {
            let w = 1.0 / (self.own + noise);
            (sum + ratio * w, weight + w)
        });
        (sum / weight, 1.0 / weight)
    }

    /// Quanto multiplicar o cálculo de uma hunt em um nível, e o erro típico do resultado.
    fn of(&self, notes: &[Note], level: f64, (mean, doubt): (f64, f64)) -> (f64, f64) {
        let Some((ratio, noise)) = at_level(notes, level) else { return (mean.exp(), (self.own + doubt).sqrt()) };
        let weight = self.own / (self.own + noise);
        ((mean + weight * (ratio - mean)).exp(), (weight * noise).sqrt().max(0.01))
    }
}

#[derive(Default)]
struct Tally {
    hours: f64,
    calculated: f64,
    kills: f64,
    level_hours: f64,
}

/// Soma as medidas do dia mais recente de uma hunt. Os dias anteriores só completam as 3 hordas.
fn newest<'a>(records: &[&'a Record]) -> Option<(Record, Vec<&'a Record>)> {
    let (first, rest) = records.split_first()?;
    let (mut whole, mut used) = ((*first).clone(), vec![*first]);
    for r in rest {
        if whole.ready() && r.day < used[used.len() - 1].day {
            break;
        }
        whole.absorb(r);
        used.push(r);
    }
    Some((whole, used))
}

/// Quando e com que cuidado olhar as hunts.
#[derive(Clone, Copy)]
struct Moment {
    /// Nível do Pokemon.
    level: f64,
    /// Ainda vale a tipagem de hoje.
    today: bool,
    /// Maior golpe aceito, em partes do HP. Quem já está caindo não deve ir para onde batem mais forte.
    hardest: f64,
}

/// Rendimento por hora em um nível. O XP é sem bônus.
#[derive(Debug, Clone, Copy, Default)]
struct Rate {
    xp: f64,
    kills: f64,
    toll: Toll,
    /// Erro típico.
    error: f64,
}

/// O que a conta é agora.
struct Scene<'a> {
    history: &'a History,
    now: &'a Situation,
    day: i64,
    day_type: Option<Type>,
    secs_left_today: f64,
    bonus: f64,
    /// Cartão do Pokemon em campo.
    build: Option<String>,
}

impl Scene<'_> {
    fn is_mine(&self, r: &Record) -> bool {
        r.trainer == self.now.trainer && r.is_of(&self.now.active.name, &self.now.active.id) && (0..KEEP_DAYS).contains(&(self.day - r.day))
    }

    fn is_here(&self, hunt: &str, level: u32) -> bool {
        self.now.hunt.as_ref().is_some_and(|(h, l)| h == hunt && *l == level)
    }

    /// Medida de outro Pokemon igual a este, como os iniciais, no mesmo nível ou em outro: mesma espécie, mesmo
    /// cartão, mesmos golpes e o mesmo IV em cada atributo. Sem saber os IVs de cada um, não são iguais. Onde a
    /// tipagem do dia mexe nos selvagens, o Shield do Novato de cada conta muda a luta, e a medida não serve.
    fn is_twin(&self, r: &Record) -> bool {
        let split = self.now.active.card.and_then(|c| c.split());
        self.build.as_ref() == Some(&r.build) && split.is_some() && split == r.split && !self.is_mine(r) && (0..KEEP_DAYS).contains(&(self.day - r.day))
            && !self.history.day_types.get(&r.day).is_some_and(|d| self.history.wild(&r.hunt).iter().any(|w| w.has_type(*d)))
    }

    /// A caça recente em cada hunt e dia, com o Pokemon em campo ou com um igual em outra conta. Da mais
    /// recente para a mais antiga.
    fn known(&self, recent: fn(&Record) -> Option<Record>) -> Vec<Record> {
        let known = self.history.records.iter().filter(|r| self.is_mine(r) || self.is_twin(r));
        let mut list: Vec<Record> = known.filter_map(recent).filter(Record::started).collect();
        list.sort_by_key(|r| std::cmp::Reverse(r.day));
        list
    }

    /// Nível do Pokemon em uma medida. Se o app não leu, só dá para supor o de hoje.
    fn level_in(&self, r: &Record) -> Option<f64> {
        r.pokemon_level().or((r.day == self.day && self.is_mine(r)).then_some(f64::from(self.now.active.level)))
    }
}

/// Gasto por abate em uma hunt: o usual para o quanto ela machuca, corrigido pelo que a pessoa gastou hoje.
struct Costs(Vec<(f64, f64)>);

impl Costs {
    fn usual(toll: &Toll) -> f64 {
        USUAL_EXPENSES + toll.hp_per_kill * COINS_PER_HP
    }

    fn per_kill(&self, toll: &Toll) -> f64 {
        let usual = Self::usual(toll);
        let unlike = |c: &(f64, f64)| (c.0 / usual).ln().abs();
        usual * self.0.iter().min_by(|a, b| unlike(a).total_cmp(&unlike(b))).map_or(1.0, |c| c.1)
    }

    fn profit(&self, c: &Candidate, rate: &Rate) -> f64 {
        if c.curves.is_none() { c.coins_measured } else { rate.kills * (coins_per_kill(c.level) - self.per_kill(&rate.toll)) }
    }
}

/// Faz as contas de uma conta e guarda as simulações, que são a parte demorada.
#[derive(Default)]
pub struct Planner {
    /// Pokemon em campo, com a força já descoberta.
    fighter: Option<Fighter>,
    /// Erro típico da medida de onde saiu a força, quando ela não saiu do cartão.
    measure_noise: Option<f64>,
    curves: Vec<Curve>,
    index: HashMap<CurveKey, usize>,
    correction: Correction,
    /// Avisos já dados: qual, para qual hunt e em que dia do jogo.
    warned: HashSet<(&'static str, String, i64)>,
    /// Troca recomendada agora e desde quando.
    steady: Option<(String, i64)>,
    /// Hunt em que a conta está e a que o app recomenda no lugar dela.
    chosen: Option<(String, String)>,
}

impl Planner {
    pub fn outlook(&mut self, history: &History, now: &Situation, unix_secs: i64) -> Outlook {
        let day = game_day(unix_secs);
        let saved_bonus = history.bonus.get(&now.trainer).copied();
        let scene = Scene {
            history,
            now,
            day,
            day_type: history.day_types.get(&day).copied(),
            secs_left_today: secs_left_today(unix_secs),
            build: build_of(&now.active),
            bonus: 1.0 + now.xp_bonus.map(|b| b.trainer).or(saved_bonus).unwrap_or(0.0) / 100.0,
        };
        let only_easy = self.find_strength(&scene);
        let (candidates, checks) = self.candidates(&scene);
        let costs = self.costs(&scene);

        let here = candidates.iter().position(|c| scene.is_here(&c.hunt, c.level));
        let level = f64::from(now.active.level) + now.active.progress;
        let mut moment = Moment { level, today: true, hardest: f64::INFINITY };
        if let Some(h) = here.filter(|&h| candidates[h].exits_today >= 2) {
            moment.hardest = 1.2 * self.rates(&candidates[h..=h], Some(0), moment, 0.0)[0].toll.worst_hit;
        }
        let rates = self.rates(&candidates, here, moment, 0.0);
        let ahead = self.rates(&candidates, here, Moment { level: level * LOOK_AHEAD, ..moment }, 0.0);
        // Enquanto a outra hunt render mais, a recomendação fica: a sorte de alguns abates não pode apagá-la.
        let kept = self.chosen.take().zip(here).and_then(|((from, to), h)| {
            let still = |i: usize| candidates[i].label() == to && rates[i].xp > rates[h].xp && candidates[i].level <= now.trainer_level;
            (candidates[h].label() == from).then(|| (0..candidates.len()).find(|&i| still(i))).flatten()
        });
        let best = choose(&candidates, &rates, &ahead, here, now.trainer_level).or(kept);
        self.chosen = here.zip(best).map(|(h, b)| (candidates[h].label(), candidates[b].label()));
        let route = self.route(&scene, &candidates, moment, best.or(here), &costs);
        let summary = |i: usize| HuntSummary {
            hunt: candidates[i].hunt.clone(),
            level: candidates[i].level,
            pokemon: now.active.name.clone(),
            pokemon_level: Some(f64::from(now.active.level)),
            secs: 0.0,
            xp_per_hour: rates[i].xp * scene.bonus,
            coins_per_hour: Some(costs.profit(&candidates[i], &rates[i])),
            kills_per_hour: rates[i].kills,
            exits: 0,
            source: if candidates[i].measured { "measured" } else { "calculated" },
            margin: rates[i].error * CONFIDENCE * 100.0,
            xp_per_kill: xp_per_kill(candidates[i].level),
            known_kills: candidates[i].known_kills,
        };
        let mut order: Vec<usize> = (0..candidates.len())
            .filter(|&i| rates[i].xp > 0.0 && (Some(i) == here || candidates[i].level <= now.trainer_level))
            .collect();
        order.sort_by(|&a, &b| rates[b].xp.total_cmp(&rates[a].xp));
        // A hunt atual aparece sempre, mesmo longe do topo.
        if let Some(place) = order.iter().position(|&i| Some(i) == here).filter(|p| *p >= LISTED) {
            order.swap(place, LISTED - 1);
        }
        order.truncate(LISTED);

        let errors: Vec<f64> = checks.iter().filter(|c| c.ready).map(|c| (c.predicted_xp / c.measured_xp - 1.0).abs()).collect();
        Outlook {
            pokemon: now.active.name.clone(),
            pokemon_level: now.active.level,
            hunt: now.hunt.clone(),
            walk_secs: WALK_SECS,
            xp_bonus: (scene.bonus - 1.0) * 100.0,
            advice: advise(&scene, &candidates, &rates, here, best, only_easy, &costs),
            ranking: order.into_iter().map(summary).collect(),
            route,
            check: checks.into_iter().find(|c| scene.is_here(&c.hunt, c.level)),
            average_error: 100.0 * errors.iter().sum::<f64>() / errors.len().max(1) as f64,
            checked_hunts: errors.len(),
            missing_day_type: scene.day_type.is_none(),
            area_move: now.active.area_move,
            needs_sheet: now.active.card.is_some_and(|c| c.split().is_none()),
        }
    }

    /// Descobre a força do Pokemon, pelo cartão ou por uma medida. Devolve se só há medidas em hunts fáceis
    /// demais para mostrar a força.
    fn find_strength(&mut self, scene: &Scene) -> bool {
        let active = &scene.now.active;
        let named = species(&active.species).or_else(|| species(&active.name));
        let me = named.cloned().or_else(|| unnamed(&active.types)).map(|me| match active.z_move {
            Some(z) => me.with_z_move(z),
            None => me,
        });
        // Sem saber a espécie, os atributos dela são um chute, e o cartão não ajuda.
        let card = active.card.filter(|_| named.is_some() && active.level > 0);
        let by_card = me.clone().zip(card).map(|(me, card)| Fighter::from_card(me, 1.0, card));

        // A medida que melhor mostra a força: a da hunt atual, ou a mais recente em outra. As fáceis por último.
        let easy = |r: &Record| r.per_hour(r.kills as f64) >= EASY_KILLS;
        let lately = scene.known(Record::lately);
        // O cartão já diz a força: só 3 hordas bastam para desmentir. Poucos abates podem ser sorte.
        let usable = |r: &&Record| by_card.is_none() && scene.is_mine(r) || r.ready() && scene.level_in(r).is_some();
        let measure = lately.iter().filter(usable).max_by_key(|r| {
            (!easy(r), r.ready(), r.day == scene.day && scene.is_here(&r.hunt, r.level), r.day, r.hordes)
        });
        let by_measure = measure.zip(me).and_then(|(r, me)| {
            let kills = r.per_hour(r.kills as f64);
            let level = scene.level_in(r).unwrap_or(f64::from(active.level));
            let ground = self.ground(scene, &r.hunt, r.level, scene.history.day_types.get(&r.day).copied());
            // Perto do ritmo máximo, a medida só mostra uma força mínima.
            let agrees = |f: &Fighter, trust: f64| {
                let ratio = kills / f.at_level(level).kills_per_hour(&ground);
                (ratio - 1.0).abs() <= trust || easy(r) && ratio < 1.0
            };
            if by_card.as_ref().is_some_and(|f| agrees(f, CARD_TRUST + r.margin())) {
                return None;
            }
            // Cada horda muda um pouco a medida: só recomeça a conta quando a diferença aparece.
            let same = self.fighter.take().filter(|f| self.measure_noise.is_some() && f.is_same_species(&me) && agrees(f, 0.03));
            same.or_else(|| Fighter::from_measure(me, level, &ground, kills).map(|f| f.at_level(1.0)))
        });
        let only_easy = by_card.is_none() && measure.is_some_and(easy);
        self.measure_noise = by_measure.as_ref().and(measure).map(|r| r.margin() / CONFIDENCE);
        let fighter = by_measure.or(by_card);
        if self.fighter != fighter {
            self.curves.clear();
            self.index.clear();
        }
        self.fighter = fighter;
        only_easy
    }

    fn ground(&self, scene: &Scene, hunt: &str, level: u32, day_type: Option<Type>) -> Ground {
        Ground { wild: scene.history.wild(hunt), level, day_type, shielded: scene.now.shielded }
    }

    /// Onde ficam as simulações de uma hunt. Dias em que a tipagem não muda nada nela dividem as mesmas.
    fn curve(&mut self, scene: &Scene, hunt: &str, level: u32, day_type: Option<Type>) -> Option<usize> {
        let fighter = self.fighter.as_ref()?;
        let mut ground = self.ground(scene, hunt, level, day_type);
        if ground.wild.is_empty() {
            return None;
        }
        ground.day_type = day_type.filter(|d| fighter.is_changed_by(*d, &ground));
        let key = (area_name(hunt).to_string(), level, ground.wild.len(), ground.day_type.map(|d| (d, ground.shielded)));
        let next = self.curves.len();
        let found = *self.index.entry(key).or_insert(next);
        if found == next {
            self.curves.push(Curve { ground, nodes: HashMap::new() });
        }
        Some(found)
    }

    fn kills(&mut self, curve: usize, level: f64) -> f64 {
        let fighter = self.fighter.as_ref().expect("só existe simulação com a força conhecida");
        self.curves[curve].kills(fighter, level)
    }

    /// O que o cálculo previa para as mesmas horas de caça de algumas medidas.
    fn tally(&mut self, scene: &Scene, records: &[&Record]) -> Tally {
        let mut t = Tally::default();
        for r in records {
            let Some(at) = scene.level_in(r) else { continue };
            let Some(curve) = self.curve(scene, &r.hunt, r.level, scene.history.day_types.get(&r.day).copied()) else { continue };
            let hours = r.secs / 3600.0;
            t.hours += hours;
            t.calculated += self.kills(curve, at) * hours;
            t.kills += r.kills as f64;
            t.level_hours += at * hours;
        }
        t
    }

    /// As hunts que a conta conhece, com o cálculo corrigido pelas medidas, e o previsto ao lado do medido.
    fn candidates(&mut self, scene: &Scene) -> (Vec<Candidate>, Vec<Check>) {
        let history = scene.history;
        let mut spots: Vec<(String, u32)> = scene.now.hunt.clone().into_iter().collect();
        let add = |spots: &mut Vec<(String, u32)>, hunt: &str, level: u32| {
            if !spots.iter().any(|(h, _)| area_name(h) == area_name(hunt)) {
                spots.push((hunt.to_string(), level));
            }
        };
        // Sem o nível do Pokemon na época, uma medida não diz nada sobre a força de hoje.
        let can_simulate = self.fighter.is_some();
        let known = |recent| {
            let mut records = scene.known(recent);
            records.retain(|r| if can_simulate { scene.level_in(r).is_some() } else { scene.is_mine(r) });
            records
        };
        let records = known(Record::settled);
        // O previsto fica ao lado do que a conta mediu há pouco, que é o que ela vê no jogo.
        let lately = known(Record::lately);
        // Se o jogo mudou o nível de uma hunt, a medida antiga não vale mais.
        for r in records.iter().filter(|r| history.areas.get(area_name(&r.hunt)).is_none_or(|a| a.level == r.level)) {
            add(&mut spots, &r.hunt, r.level);
        }
        for area in history.areas.values() {
            add(&mut spots, &area.name, area.level);
        }

        let mut candidates = Vec::new();
        let mut notes: Vec<Vec<Note>> = Vec::new();
        // O que esta conta mediu em cada hunt, e de qual das medidas acima não tirar o previsto.
        let mut checks: Vec<(usize, Check)> = Vec::new();
        for (hunt, level) in spots {
            let curves = self.curve(scene, &hunt, level, scene.day_type).zip(self.curve(scene, &hunt, level, None));
            let in_here = |r: &&Record| r.hunt == hunt && r.level == level;
            let here: Vec<&Record> = records.iter().filter(in_here).collect();
            let mine: Vec<&Record> = lately.iter().filter(in_here).filter(|r| scene.is_mine(r)).collect();
            let exits_today = mine.iter().find(|r| r.day == scene.day).map_or(0, |r| r.exits);
            // Sem o cálculo para descontar o nível, a medida de outra conta não serve.
            let whole = newest(if curves.is_some() { &here } else { &mine });
            let mut measures = Vec::new();
            for r in whole.iter().filter(|_| curves.is_some()).flat_map(|(_, used)| used) {
                let t = self.tally(scene, &[r]);
                if t.calculated > 0.0 {
                    measures.push(Note { level: (t.level_hours / t.hours).ln(), ratio: (t.kills / t.calculated).ln(), noise: r.margin() / CONFIDENCE });
                }
            }
            if !measures.is_empty() {
                if let Some((r, used)) = newest(&mine) {
                    let Tally { hours, calculated, kills, level_hours } = self.tally(scene, &used);
                    checks.push((notes.len(), Check {
                        hunt: hunt.clone(),
                        level,
                        pokemon_level: level_hours / hours,
                        secs: r.secs,
                        predicted_xp: calculated / hours * xp_per_kill(level) * scene.bonus,
                        measured_xp: kills / hours * xp_per_kill(level) * scene.bonus,
                        measured_margin: r.margin() * 100.0,
                        kills: r.kills,
                        ready: r.ready(),
                    }));
                }
                notes.push(measures.clone());
            }
            let whole = whole.map(|(r, _)| r);
            if curves.is_none() && whole.is_none() {
                continue;
            }
            candidates.push(Candidate {
                only_measured: whole.as_ref().map_or(Rate::default(), |r| {
                    let (xp, kills) = (r.per_hour(r.base_xp), r.per_hour(r.kills as f64));
                    Rate { xp, kills, error: r.margin() / CONFIDENCE, ..Rate::default() }
                }),
                coins_measured: whole.as_ref().and_then(Record::coins_per_hour).unwrap_or(0.0),
                notes: measures,
                measured: whole.as_ref().is_some_and(Record::ready),
                known_kills: whole.as_ref().map_or(0, |r| r.kills),
                exits_today,
                curves,
                hunt,
                level,
            });
        }

        // Parte do erro é da conta inteira, e aparece em todas as medidas dela. O resto é de cada hunt.
        let own = self.measure_noise.map_or(CARD_ERROR, |noise| MEASURE_ERROR.hypot(noise)).powi(2) - SHARED_ERROR.powi(2);
        // Sem saber quanto do IV está no ataque, o cálculo pode errar mais, e para o mesmo lado em todas as hunts.
        let unknown = self.fighter.as_ref().filter(|_| self.measure_noise.is_none()).map_or(0.0, Fighter::split_error);
        self.correction = Correction { own, common: SHARED_ERROR.hypot(unknown), notes };
        // O previsto de cada hunt não usa a medida dela, só as das outras: é o que o app dizia antes da troca.
        let checks = checks.into_iter().map(|(i, check)| {
            let (mean, _) = self.correction.shared(check.pokemon_level, Some(i));
            Check { predicted_xp: check.predicted_xp * mean.exp(), ..check }
        }).collect();
        (candidates, checks)
    }

    fn costs(&mut self, scene: &Scene) -> Costs {
        let Some(fighter) = &self.fighter else { return Costs(Vec::new()) };
        let today = scene.known(Record::lately).into_iter().filter(|r| r.ready() && r.day == scene.day && scene.is_mine(r));
        Costs(today.filter_map(|r| {
            let profit = r.coins_per_kill()?;
            let level = scene.level_in(&r).unwrap_or(f64::from(scene.now.active.level));
            let toll = fighter.at_level(level).toll(&self.ground(scene, &r.hunt, r.level, scene.day_type), r.per_hour(r.kills as f64));
            let usual = Costs::usual(&toll);
            Some((usual, (coins_per_kill(r.level) - profit).max(0.0) / usual))
        }).collect())
    }

    /// Rendimento de cada hunt em um nível. Fica zerado onde o Pokemon cairia o tempo todo, e onde nem o
    /// ritmo máximo passaria de `floor`.
    fn rates(&mut self, candidates: &[Candidate], here: Option<usize>, moment: Moment, floor: f64) -> Vec<Rate> {
        let fighter = self.fighter.as_ref().map(|f| f.at_level(moment.level));
        let shared = self.correction.shared(moment.level, None);
        let mut rates = vec![Rate::default(); candidates.len()];
        for (i, c) in candidates.iter().enumerate() {
            let Some((with_day, without)) = c.curves else {
                rates[i] = c.only_measured;
                continue;
            };
            let xp = xp_per_kill(c.level);
            let (factor, error) = self.correction.of(&c.notes, moment.level, shared);
            if MAX_KILLS * xp * factor < floor {
                continue;
            }
            let curve = if moment.today { with_day } else { without };
            let kills = self.kills(curve, moment.level) * factor;
            let Some(fighter) = fighter.as_ref().filter(|_| kills > 0.0) else { continue };
            let toll = fighter.toll(&self.curves[curve].ground, kills);
            if Some(i) == here || !toll.is_deadly() && toll.worst_hit <= moment.hardest {
                rates[i] = Rate { xp: kills * xp, kills, toll, error };
            }
        }
        rates
    }

    /// Caminho das próximas trocas, de quando a hunt atual deixa de ser a melhor em diante.
    fn route(&mut self, scene: &Scene, candidates: &[Candidate], start_at: Moment, start: Option<usize>, costs: &Costs) -> Vec<Leg> {
        let (now, mut legs) = (scene.now, Vec::new());
        let Some(mut current) = start else { return legs };
        let pokemon_bonus = now.xp_bonus.map_or(scene.bonus, |b| 1.0 + b.pokemon / 100.0);
        let from = start_at.level;
        let trainer_from = total_xp(f64::from(now.trainer_level) + now.trainer_progress);
        let mut trainer_level = now.trainer_level;
        let (mut level, mut secs) = (from, 0.0);
        for step in 1..=HORIZON_LEVELS {
            let next = f64::from(now.active.level + step);
            let moment = Moment { level, today: secs < scene.secs_left_today, ..start_at };
            let pace = self.rates(&candidates[current..=current], Some(0), moment, 0.0)[0];
            if pace.xp <= 0.0 {
                break;
            }
            secs += (total_xp(next) - total_xp(level)) / (pace.xp * pokemon_bonus) * 3600.0;
            level = next;
            if secs > HORIZON_SECS {
                break;
            }
            // O XP de cada abate é o mesmo para os dois; só o bônus muda.
            let before = trainer_level;
            let trainer_xp = trainer_from + (total_xp(level) - total_xp(from)) * scene.bonus / pokemon_bonus;
            while total_xp(f64::from(trainer_level + 1)) <= trainer_xp {
                trainer_level += 1;
            }

            let moment = Moment { level, today: secs < scene.secs_left_today, ..start_at };
            let floor = self.rates(&candidates[current..=current], Some(0), moment, 0.0)[0].xp;
            let rates = self.rates(candidates, Some(current), moment, floor);
            if !(0..candidates.len()).any(|i| wins(candidates, &rates, Some(current), trainer_level, i)) {
                continue;
            }
            let ahead = self.rates(candidates, Some(current), Moment { level: level * LOOK_AHEAD, ..moment }, floor);
            let Some(target) = choose(candidates, &rates, &ahead, Some(current), trainer_level) else { continue };
            let c = &candidates[target];
            let unlocks_at = (c.level > before).then_some(c.level);
            legs.push(Leg {
                hunt: c.hunt.clone(),
                level: c.level,
                at_level: now.active.level + step,
                unlocks_at,
                between: if legs.is_empty() && unlocks_at.is_none() { self.doubt(scene, c, &candidates[current], moment) } else { None },
                secs,
                xp_per_hour: rates[target].xp * scene.bonus,
                coins_per_hour: costs.profit(c, &rates[target]),
                kills_per_hour: rates[target].kills,
                margin: rates[target].error * CONFIDENCE * 100.0,
            });
            current = target;
            if legs.len() == LISTED_LEGS {
                break;
            }
        }
        legs
    }

    /// Entre que níveis a troca de `here` para `target` pode ficar, com o erro típico dos dois cálculos.
    fn doubt(&mut self, scene: &Scene, target: &Candidate, here: &Candidate, moment: Moment) -> Option<(u32, u32)> {
        let mut at = |c: &Candidate| self.rates(std::slice::from_ref(c), None, moment, 0.0)[0].error;
        let error = at(target).hypot(at(here));
        let mut first = |target_share: f64| {
            (scene.now.active.level..=scene.now.active.level + HORIZON_LEVELS).find(|&level| {
                let mut xp = |c: &Candidate| self.rates(std::slice::from_ref(c), None, Moment { level: f64::from(level), ..moment }, 0.0)[0].xp;
                xp(target) * target_share > xp(here)
            })
        };
        Some((first(1.0 + error)?, first(1.0 - error)?))
    }

    /// Aviso de que a hora da troca chegou ou está chegando, uma vez por dia do jogo para cada hunt.
    pub fn notice(&mut self, outlook: &Outlook, unix_secs: i64) -> Option<Notice> {
        let day = game_day(unix_secs);
        let advice = &outlook.advice;
        if let Some(target) = advice.target.clone() {
            let since = self.steady.take().filter(|(t, _)| *t == target).map_or(unix_secs, |(_, since)| since);
            self.steady = Some((target.clone(), since));
            if unix_secs - since < STEADY_SECS {
                return None;
            }
            return self.warned.insert(("now", target, day)).then(|| Notice {
                title: "📈 Hora de trocar de hunt",
                text: format!("{}. {}", advice.title, advice.reason),
            });
        }
        self.steady = None;
        let leg = outlook.route.first().filter(|leg| advice.action == "stay" && leg.secs <= SOON_SECS)?;
        let target = format!("{} Nv {}", leg.hunt, leg.level);
        self.warned.insert(("soon", target.clone(), day)).then(|| Notice {
            title: "⏳ Troca de hunt chegando",
            text: format!(
                "Em cerca de {:.0} min, no Nv {} do {}, {target} passa a render mais: {} XP/h.",
                (leg.secs / 60.0).ceil(), leg.at_level, outlook.pokemon, compact(leg.xp_per_hour)
            ),
        })
    }
}

/// A hunt `i` já rende mais XP que `here`. Entre duas hunts já medidas, cada abate muda um pouco a conta, e uma
/// vantagem pequena demais faria a recomendação ir e voltar.
fn wins(candidates: &[Candidate], rates: &[Rate], here: Option<usize>, trainer_level: u32, i: usize) -> bool {
    let floor = here.map_or(0.0, |h| {
        let both = candidates[i].measured && candidates[h].measured;
        let lead = if both { LEAD.max(0.5 * rates[i].error.hypot(rates[h].error)) } else { LEAD };
        rates[h].xp * (1.0 + lead)
    });
    Some(i) != here && candidates[i].level <= trainer_level && rates[i].xp > 0.0 && rates[i].xp >= floor
}

/// A hunt para onde vale ir: das que já rendem mais XP que `here`, a que mais vai render logo adiante.
fn choose(candidates: &[Candidate], rates: &[Rate], ahead: &[Rate], here: Option<usize>, trainer_level: u32) -> Option<usize> {
    let floor = here.map_or(0.0, |h| ahead[h].xp * (1.0 + LEAD_AHEAD));
    let good = |i: &usize| wins(candidates, rates, here, trainer_level, *i) && ahead[*i].xp > 0.0 && ahead[*i].xp >= floor;
    (0..candidates.len()).filter(good).max_by(|&a, &b| ahead[a].xp.total_cmp(&ahead[b].xp))
}

fn advise(
    scene: &Scene, candidates: &[Candidate], rates: &[Rate], here: Option<usize>, best: Option<usize>, only_easy: bool, costs: &Costs,
) -> Advice {
    let now = scene.now;
    let pokemon = &now.active.name;
    let advice = |action, title: String, reason: String| Advice { action, title, reason, target: None };
    let xp = |i: usize| compact(rates[i].xp * scene.bonus);
    let known = here.filter(|&h| rates[h].xp > 0.0);

    if let Some(best) = best {
        let c = &candidates[best];
        let danger = if rates[best].toll.worst_hit >= HARD_HIT {
            format!(" Um golpe de lá pode tirar {:.0}% do HP do seu Pokemon, então cuidado com quedas.", rates[best].toll.worst_hit * 100.0)
        } else {
            String::new()
        };
        let Some(h) = known else {
            let title = format!("Vá para {}", c.label());
            return advice("go", title, format!("É a hunt que mais rende XP para o seu {pokemon} agora: {} XP/h.{danger}", xp(best)));
        };
        let gain = rates[best].xp / rates[h].xp - 1.0;
        let sure = gain > rates[best].error.hypot(rates[h].error) * CONFIDENCE;
        let doubt = if sure { String::new() } else { " A diferença é pequena: os primeiros abates lá confirmam.".to_string() };
        let gain = if gain >= 2.0 { "mais de 3 vezes".to_string() } else { format!("{:.0}% a mais que", gain * 100.0) };
        return Advice {
            action: if sure { "switch" } else { "test" },
            title: format!("{} {}", if sure { "Troque para" } else { "Teste" }, c.label()),
            reason: format!(
                "Ela deve render {} XP/h, {gain} os {} de {}. Coins: {} por hora contra {}.{doubt}{danger}",
                xp(best), xp(h), candidates[h].label(), compact(costs.profit(c, &rates[best])), compact(costs.profit(&candidates[h], &rates[h]))
            ),
            target: Some(c.label()),
        };
    }

    let others = || (0..candidates.len()).filter(|&i| Some(i) != here && rates[i].xp > 0.0 && candidates[i].level <= now.trainer_level);
    let Some(h) = known else {
        return match &now.hunt {
            Some((hunt, level)) => {
                let reason = "O app não leu o cartão do seu Pokemon. Os primeiros abates aqui já mostram a força dele.";
                advice("wait", format!("Conferindo {hunt} Nv {level}"), reason.into())
            }
            None => advice("alone", "Falta conhecer as hunts".into(), OPEN_MAP.into()),
        };
    };
    let Some(second) = others().max_by(|&a, &b| rates[a].xp.total_cmp(&rates[b].xp)) else {
        return advice("alone", "Falta conhecer outras hunts".into(), OPEN_MAP.into());
    };
    if only_easy && !candidates[second].measured {
        let reason = "Aqui os selvagens caem quase no ritmo máximo, e o app não leu o cartão do seu Pokemon. Os primeiros abates em uma hunt de nível mais alto mostram a força dele.";
        return advice("alone", "Hunt fácil demais para comparar".into(), reason.into());
    }
    let reason = if rates[second].xp > rates[h].xp {
        format!("{} rende quase o mesmo, {} XP/h contra {}: a diferença não paga a troca.", candidates[second].label(), xp(second), xp(h))
    } else {
        format!("É a hunt que mais rende XP para o seu {pokemon} agora: {} XP/h. Depois dela vem {}, com {}.", xp(h), candidates[second].label(), xp(second))
    };
    advice("stay", format!("Fique em {}", candidates[h].label()), reason)
}

const OPEN_MAP: &str = "Abra o Mapa do jogo em modo Lista, uma vez em cada região. O app lê o nível das hunts e calcula quanto cada uma rende.";

/// O mesmo formato dos números do painel: 81.20M, 498.0K.
fn compact(n: f64) -> String {
    match n.abs() {
        a if a >= 1e9 => format!("{:.2}B", n / 1e9),
        a if a >= 1e6 => format!("{:.2}M", n / 1e6),
        a if a >= 1e3 => format!("{:.1}K", n / 1e3),
        _ => format!("{n:.0}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forecast::{Card, Split, ZMove};
    use crate::hunts::{Levels, Sample, Spot, HORDE};
    use crate::parser::{ActivePokemon, Area, XpBonus};

    /// 1/1/2027 às 9h em Brasília: faltam 9 horas para o dia do jogo virar.
    const AGORA: i64 = 1_798_804_800;
    const VENENO: Type = 7;

    fn hoje() -> i64 {
        game_day(AGORA)
    }

    /// Hunts que as contas de verdade conheciam quando mandaram as medidas, e outras vizinhas.
    const HUNTS: [(&str, u32); 22] = [
        ("Larvitar", 290), ("Spinarak", 230), ("Forretress", 440), ("Sunkern", 200), ("Slugma", 230), ("Parasect", 50),
        ("Numel", 500), ("Magneton", 80), ("Tangela", 50), ("Venomoth", 60), ("Victreebel", 60), ("Vileplume", 70),
        ("Pupitar", 380), ("Nincada", 500), ("Magcargo", 470), ("Houndour", 260), ("Delibird", 320), ("Pineco", 230),
        ("Smoochum", 290), ("Swinub", 230), ("Cyndaquil", 260), ("Magby", 290),
    ];

    struct Conta {
        history: History,
        now: Situation,
        planner: Planner,
    }

    impl Conta {
        /// Uma conta com o cartão "P2 IV 162 Q 1,600", na primeira das `hunts`.
        fn nova(pokemon: &str, level: u32, trainer_level: u32, hunts: &[(&str, u32)]) -> Self {
            let mut history = History::default();
            history.learn_areas(hunts.iter().map(|&(name, level)| Area { name: name.into(), level, others: Vec::new() }).collect());
            history.learn_day_type(hoje(), VENENO);
            let card = Some(Card::new(2, 1.6, 162.0, false, false));
            let active = ActivePokemon { name: pokemon.into(), species: pokemon.into(), level, card, ..ActivePokemon::default() };
            let now = Situation {
                trainer: "conta".into(), trainer_level, trainer_progress: 0.0, active,
                hunt: Some((hunts[0].0.into(), hunts[0].1)),
                xp_bonus: Some(XpBonus { trainer: 400.0, pokemon: 400.0 }), shielded: true,
            };
            Conta { history, now, planner: Planner::default() }
        }

        fn em(mut self, hunt: &str, level: u32) -> Self {
            self.now.hunt = Some((hunt.into(), level));
            self
        }

        fn mede(&mut self, hunt: &str, level: u32, hordes: u32, kills_h: f64, coins_h: f64) {
            self.mede_no_dia(hoje(), hunt, level, hordes, kills_h, coins_h);
        }

        fn mede_no_dia(&mut self, day: i64, hunt: &str, level: u32, hordes: u32, kills_h: f64, coins_h: f64) {
            (0..hordes).for_each(|_| self.caca(day, hunt, level, HORDE, kills_h, coins_h));
        }

        /// Alguns abates lidos de uma vez, pelo mesmo caminho das leituras de verdade.
        fn caca(&mut self, day: i64, hunt: &str, level: u32, kills: u64, kills_h: f64, coins_h: f64) {
            let secs = kills as f64 * 3600.0 / kills_h;
            let sample = Sample {
                spot: Spot { trainer: self.now.trainer.clone(), hunt: hunt.into(), level, pokemon: self.now.active.name.clone(), id: self.now.active.id.clone() },
                xp_bonus: 400.0, secs, xp: (kills as f64 * xp_per_kill(level) * 5.0) as u64, coins: Some((secs / 3600.0 * coins_h) as i64),
                kills, away: false, pokemon_level: self.now.active.level, build: build_of(&self.now.active),
                split: self.now.active.card.and_then(|c| c.split()), from: Levels::default(), to: Levels::default(),
            };
            let known = self.history.areas.clone();
            self.history.add(sample, day);
            self.history.areas = known;
        }

        fn olha(&mut self) -> Outlook {
            self.planner.outlook(&self.history, &self.now, AGORA)
        }
    }

    fn perto(a: f64, b: f64, tolerancia: f64) -> bool {
        (a / b - 1.0).abs() <= tolerancia
    }

    fn rende<'a>(o: &'a Outlook, hunt: &str) -> &'a HuntSummary {
        o.ranking.iter().find(|h| h.hunt == hunt).unwrap_or_else(|| panic!("{hunt} fora da lista: {:?}", o.ranking))
    }

    fn rende_de(ranking: &[HuntSummary], hunt: &str) -> f64 {
        ranking.iter().find(|h| h.hunt == hunt).unwrap().kills_per_hour
    }

    #[test]
    fn recomenda_na_hora_sem_nenhuma_medida() {
        let o = Conta::nova("Blastoise", 562, 564, &HUNTS).olha();
        assert_eq!((o.advice.action, o.advice.title.as_str()), ("switch", "Troque para Numel Nv 500"));
        assert!(o.advice.reason.starts_with("Ela deve render ") && o.advice.reason.contains("a mais que os "), "{}", o.advice.reason);
        assert_eq!((o.check, o.checked_hunts, o.ranking.len()), (None, 0, LISTED));

        // Fora de uma hunt, diz para onde ir.
        let mut c = Conta::nova("Blastoise", 562, 564, &HUNTS);
        c.now.hunt = None;
        assert_eq!(c.olha().advice.title, "Vá para Numel Nv 500");
    }

    #[test]
    fn a_troca_fica_no_nivel_em_que_outra_hunt_passa_a_render_mais() {
        let mut c = Conta::nova("Charizard", 455, 458, &HUNTS).em("Sunkern", 200);
        let o = c.olha();
        assert_eq!(o.advice.action, "stay", "{:?}", o.advice);
        let troca = o.route[0].clone();
        assert_eq!((troca.hunt.as_str(), troca.unlocks_at), ("Forretress", None));
        let (cedo, tarde) = troca.between.unwrap();
        assert!(cedo <= troca.at_level && troca.at_level <= tarde, "{troca:?}");

        // Subindo de nível, a data da troca não foge, e o rendimento de lá é o prometido.
        c.now.active.level = troca.at_level - 2;
        let o = c.olha();
        assert_eq!((o.advice.action, o.route[0].at_level), ("stay", troca.at_level));
        assert!(o.route[0].secs < troca.secs / 5.0);
        c.now.active.level = troca.at_level;
        let o = c.olha();
        assert_eq!(o.advice.target.as_deref(), Some("Forretress Nv 440"));
        let (aqui, la) = (rende(&o, "Sunkern").xp_per_hour, rende(&o, "Forretress").xp_per_hour);
        assert!(perto(la, aqui, 0.03) && la > aqui && perto(la, troca.xp_per_hour, 0.001), "{aqui} {la} {troca:?}");
        let la = c.em("Forretress", 440).olha();
        assert_eq!(la.advice.action, "stay");
        assert!(perto(la.ranking[0].xp_per_hour, troca.xp_per_hour, 0.001));
    }

    #[test]
    fn hunt_bloqueada_entra_no_caminho_quando_o_treinador_alcanca_o_nivel() {
        let mut c = Conta::nova("Blastoise", 384, 407, &HUNTS);
        let o = c.olha();
        assert_eq!(o.advice.action, "stay");
        assert!(o.ranking.iter().all(|h| h.level <= 407));
        let numel = &o.route[0];
        assert_eq!((numel.hunt.as_str(), numel.unlocks_at, numel.between), ("Numel", Some(500), None));
        // O treinador tem mais níveis para subir, mas cada um custa o mesmo XP para os dois.
        let xp = total_xp(500.0) - total_xp(407.0);
        let (antes, depois) = (total_xp(f64::from(numel.at_level - 1)), total_xp(f64::from(numel.at_level)));
        assert!((antes..=depois).contains(&(total_xp(384.0) + xp)), "{numel:?}");
        // Com um boost só de Pokemon, ele chega mais forte à mesma hora.
        let nivel = numel.at_level;
        c.now.xp_bonus = Some(XpBonus { trainer: 400.0, pokemon: 600.0 });
        assert!(c.olha().route[0].at_level > nivel + 10);
    }

    /// 8 hunts que 4 contas de verdade mediram em dois dias: cada uma prevista sem a própria medida.
    #[test]
    fn previsto_e_medido_em_hunts_de_verdade() {
        type Medida = (&'static str, u32, f64, u32, u32);
        let contas: [(&str, &[Medida]); 5] = [
            ("Blastoise", &[("Larvitar", 290, 967.0, 560, 60)]),
            ("Charizard", &[("Forretress", 440, 390.0, 454, 20), ("Spinarak", 230, 923.0, 457, 20), ("Sunkern", 200, 996.0, 460, 3)]),
            ("Blastoise", &[("Slugma", 230, 740.0, 381, 8), ("Larvitar", 290, 719.0, 381, 20)]),
            ("Charizard", &[("Parasect", 50, 823.0, 84, 13)]),
            ("Blastoise", &[("Numel", 500, 1_049.0, 946, 65)]),
        ];
        let mut erros = Vec::new();
        for (pokemon, medidas) in contas {
            let mut c = Conta::nova(pokemon, 1, 600, &HUNTS);
            for &(hunt, level, kills_h, pokemon_level, hordes) in medidas {
                c.now.active.level = pokemon_level;
                c.mede(hunt, level, hordes, kills_h, 500_000.0);
            }
            let o = c.olha();
            assert_eq!(o.checked_hunts, medidas.len());
            erros.push((o.average_error, medidas.len() as f64));
            for &(hunt, level, kills_h, pokemon_level, _) in medidas {
                c.now.hunt = Some((hunt.into(), level));
                let check = c.olha().check.unwrap();
                assert!(perto(check.measured_xp, kills_h * xp_per_kill(level) * 5.0, 0.001) && check.pokemon_level.round() == f64::from(pokemon_level), "{check:?}");
                assert!(perto(check.predicted_xp, check.measured_xp, 0.12), "{pokemon}: {check:?}");
            }
        }
        let medio = erros.iter().map(|(e, n)| e * n).sum::<f64>() / 8.0;
        assert!(medio < 5.0, "{medio} {erros:?}");
    }

    #[test]
    fn o_que_a_conta_mediu_corrige_todas_as_hunts() {
        let mut c = Conta::nova("Charizard", 455, 458, &HUNTS).em("Spinarak", 230);
        let antes = c.olha();
        let calculado = rende(&antes, "Spinarak").clone();
        c.mede("Spinarak", 230, 40, calculado.kills_per_hour * 0.92, 700_000.0);
        let depois = c.olha();
        // Lá vale a medida; nas outras, só a parte do erro que é da conta.
        let la = rende(&depois, "Spinarak");
        assert!(perto(la.kills_per_hour, calculado.kills_per_hour * 0.92, 0.02), "{la:?}");
        assert!(la.source == "measured" && la.margin < 4.0 && calculado.margin > 7.0, "{la:?}");
        let razao = rende(&depois, "Sunkern").kills_per_hour / rende(&antes, "Sunkern").kills_per_hour;
        assert!((0.94..0.99).contains(&razao), "{razao}");
        assert!(rende(&depois, "Sunkern").margin < rende(&antes, "Sunkern").margin);
        // O previsto ao lado do medido é o de antes de medir: não pode se ajustar sozinho.
        let check = depois.check.unwrap();
        assert!(perto(check.predicted_xp, calculado.xp_per_hour, 0.001) && perto(check.predicted_xp / check.measured_xp, 1.0 / 0.92, 0.001), "{check:?}");
        assert!((depois.average_error - 8.7).abs() < 0.1);
    }

    #[test]
    fn seguir_a_recomendacao_nunca_da_voltas() {
        // Cada hunt rende de verdade até 12% a mais ou a menos que o cálculo.
        for semente in 0..12_u64 {
            let verdade = |hunt: &str| {
                let h = hunt.bytes().fold(semente + 1, |h, b| h.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(u64::from(b)));
                0.88 + 0.24 * ((h >> 33) % 1_000) as f64 / 1_000.0
            };
            let mut c = Conta::nova("Charizard", 455, 458, &HUNTS).em("Pineco", 230);
            let mut puro = Conta::nova("Charizard", 455, 458, &HUNTS);
            let mut visitadas = vec!["Pineco".to_string()];
            loop {
                let (hunt, level) = c.now.hunt.clone().unwrap();
                puro.now.hunt = c.now.hunt.clone();
                c.mede(&hunt, level, 4, rende(&puro.olha(), &hunt).kills_per_hour * verdade(&hunt), 0.0);
                let o = c.olha();
                let Some(alvo) = o.advice.target.filter(|_| ["switch", "test"].contains(&o.advice.action)) else { break };
                let (hunt, level) = alvo.split_once(" Nv ").unwrap();
                c.now.hunt = Some((hunt.into(), level.parse().unwrap()));
                visitadas.push(hunt.into());
                assert!(visitadas.len() <= 8, "{visitadas:?}");
            }
        }
    }

    #[test]
    fn so_o_xp_decide() {
        // Hunts que o app não sabe calcular: valem só as medidas.
        let conselho = |medidas: &[(&str, f64, f64)], aqui: &str| {
            let mut c = Conta::nova("Charizard", 455, 458, &[("Sunkern", 200)]).em(aqui, 300);
            c.history.areas.clear();
            medidas.iter().for_each(|&(hunt, kills_h, coins)| c.mede(hunt, 300, 200, kills_h, coins));
            let a = c.olha().advice;
            (a.action, a.title)
        };
        let medidas = [("A", 480.0, 900_000.0), ("B", 500.0, -100_000.0), ("C", 495.0, 300_000.0)];
        assert_eq!(conselho(&medidas, "A"), ("switch", "Troque para B Nv 300".into()));
        assert_eq!(conselho(&medidas, "B").0, "stay");
        assert_eq!(conselho(&medidas[..1], "A"), ("alone", "Falta conhecer outras hunts".into()));
    }

    #[test]
    fn os_primeiros_abates_ja_confirmam_ou_desmentem() {
        let mut c = Conta::nova("Charizard", 455, 458, &HUNTS).em("Sunkern", 200);
        let previsto = rende(&c.olha(), "Sunkern").kills_per_hour;
        let comeca = |c: &mut Conta, kills: u64, kills_h: f64| {
            c.history.records.clear();
            c.caca(hoje(), "Sunkern", 200, kills, kills_h, 0.0);
            c.olha()
        };
        assert_eq!(comeca(&mut c, 2, previsto).check, None);
        // No ritmo previsto, nada muda.
        let o = comeca(&mut c, 3, 0.9 * previsto);
        let check = o.check.unwrap();
        assert!(check.kills == 3 && !check.ready && o.checked_hunts == 0 && o.advice.action == "stay", "{check:?} {:?}", o.advice);
        assert!(perto(rende_de(&o.ranking, "Sunkern"), previsto, 0.02));
        // Com metade do ritmo em 8 abates, a comparação já mostra. O número e as outras hunts esperam 3 hordas,
        // porque poucos abates podem ser sorte.
        let antes = o.ranking[1].xp_per_hour;
        let o = comeca(&mut c, 8, 0.45 * previsto);
        let check = o.check.unwrap();
        assert!(check.measured_xp < (1.0 - check.measured_margin / 100.0) * check.predicted_xp && o.advice.target.is_none_or(|t| t != "Parasect Nv 50"), "{check:?}");
        c.history.records.clear();
        c.mede("Sunkern", 200, 3, 0.45 * previsto, 0.0);
        let o = c.olha();
        assert!(rende_de(&o.ranking, "Sunkern") < 0.65 * previsto && o.ranking[1].xp_per_hour < 0.8 * antes, "{:?}", o.ranking);
    }

    /// Hunts perto das que duas contas de verdade comparavam, com o nível do Mapa.
    const VIZINHAS: [(&str, u32); 9] = [
        ("Nincada", 500), ("Silcoon", 650), ("Shedinja", 500), ("Seedot", 500), ("Wurmple", 500), ("Cascoon", 500),
        ("Walrein", 850), ("Numel", 500), ("Camerupt", 700),
    ];

    #[test]
    fn contas_com_o_mesmo_pokemon_trocam_no_mesmo_nivel() {
        // Duas contas de verdade na mesma hunt, com 4 minutos medidos em cada: o app dizia Nv 935 e Nv 978.
        let medidas = [("conta", 884, 52, 891.0), ("outra", 664, 49, 734.0)];
        let troca = |eu: &str, somadas: bool| {
            let mut c = Conta::nova("Charizard", 1, 890, &VIZINHAS);
            for (conta, nivel, abates, ritmo) in medidas.into_iter().filter(|m| somadas || m.0 == eu) {
                (c.now.trainer, c.now.active.level) = (conta.into(), nivel);
                (0..3).for_each(|_| c.caca(hoje(), "Nincada", 500, 16, ritmo, 0.0));
                c.caca(hoje(), "Nincada", 500, abates - 48, ritmo, 0.0);
            }
            let nivel = medidas.iter().find(|m| m.0 == eu).unwrap().1;
            (c.now.trainer, c.now.active.level, c.now.trainer_level) = (eu.into(), nivel, 890);
            let o = c.olha();
            let check = o.check.unwrap();
            assert_eq!((check.kills, rende_de(&o.ranking, "Nincada") > 0.0), (medidas.iter().find(|m| m.0 == eu).unwrap().2, true));
            o.route.iter().find(|l| l.hunt == "Silcoon").unwrap().at_level
        };
        assert!(troca("conta", false).abs_diff(troca("outra", false)) > 30);
        assert_eq!(troca("conta", true), troca("outra", true));
    }

    /// Nível do Pokemon e abates por hora em cada hora de caça.
    type Horas = [(u32, f64); 6];

    /// Uma noite de quatro contas de verdade, duas com cada Pokemon.
    const NOITE: [(&str, &str, &str, Horas); 4] = [
        ("a", "Blastoise", "Numel", [(962, 1_041.0), (971, 1_052.0), (979, 1_048.0), (987, 1_068.0), (995, 1_067.0), (1_003, 1_066.0)]),
        ("b", "Charizard", "Nincada", [(888, 894.0), (896, 926.0), (905, 895.0), (913, 900.0), (921, 916.0), (929, 964.0)]),
        ("c", "Blastoise", "Numel", [(857, 980.0), (867, 1_005.0), (877, 1_011.0), (886, 1_005.0), (896, 1_015.0), (905, 1_018.0)]),
        ("d", "Charizard", "Nincada", [(670, 717.0), (681, 699.0), (692, 687.0), (703, 713.0), (713, 702.0), (723, 730.0)]),
    ];

    #[test]
    fn em_uma_noite_de_verdade_a_troca_nao_muda_de_lugar() {
        let mut c = Conta::nova("Charizard", 1, 1, &VIZINHAS);
        let mut planners: Vec<Planner> = NOITE.iter().map(|_| Planner::default()).collect();
        let mut trocas: Vec<Vec<(String, u32)>> = vec![Vec::new(); 4];
        let mut erros = Vec::new();
        for hora in 0..6 {
            let entra = |c: &mut Conta, i: usize| {
                let (conta, pokemon, hunt, horas) = NOITE[i];
                (c.now.trainer, c.now.active.name, c.now.active.species) = (conta.into(), pokemon.into(), pokemon.into());
                (c.now.hunt, c.now.active.level, c.now.trainer_level) = (Some((hunt.into(), 500)), horas[hora].0, horas[hora].0 + 5);
                horas[hora].1
            };
            for i in 0..4 {
                let real = entra(&mut c, i);
                if hora > 0 {
                    let o = planners[i].outlook(&c.history, &c.now, AGORA);
                    erros.push((rende(&o, NOITE[i].2).kills_per_hour / real - 1.0).abs());
                }
                // Nessas contas, cada horda variou 6% em Numel e 16% em Nincada.
                let sorte = if NOITE[i].2 == "Numel" { 0.06 } else { 0.16 };
                for horda in 0..(real / HORDE as f64) as u32 {
                    c.caca(hoje(), NOITE[i].2, 500, HORDE, real / (1.0 + if horda % 2 == 0 { sorte } else { -sorte }), 0.0);
                }
            }
            for i in 0..4 {
                entra(&mut c, i);
                let o = planners[i].outlook(&c.history, &c.now, AGORA);
                // Quem já chegou ao nível da troca recebe a recomendação.
                let agora = o.advice.target.is_some().then(|| (o.advice.target.clone().unwrap(), c.now.active.level));
                trocas[i].push(agora.unwrap_or_else(|| (format!("{} Nv {}", o.route[0].hunt, o.route[0].level), o.route[0].at_level)));
            }
        }
        for (i, outra, hunt) in [(0, 2, "Camerupt Nv 700"), (1, 3, "Silcoon Nv 650")] {
            assert!(trocas[i].iter().all(|t| t.0 == hunt), "{trocas:?}");
            assert!(trocas[i].iter().zip(&trocas[outra]).all(|(a, b)| a.0 == b.0 && a.1.abs_diff(b.1) <= 3), "{trocas:?}");
            let niveis = || trocas[i].iter().map(|t| t.1);
            assert!(niveis().max().unwrap() - niveis().min().unwrap() <= 25, "{trocas:?}");
        }
        // O que o painel diz no começo de cada hora é o que ela rende.
        let medio = erros.iter().sum::<f64>() / erros.len() as f64;
        assert!(medio < 0.02 && erros.iter().all(|e| *e < 0.06), "{medio} {erros:?}");
    }

    #[test]
    fn a_sorte_de_alguns_abates_nao_apaga_a_recomendacao() {
        let mut c = Conta::nova("Charizard", 900, 905, &[("Nincada", 500), ("Silcoon", 650)]);
        let troca = c.olha().route[0].at_level;
        c.now.active.level = troca;
        assert_eq!(c.olha().advice.target.as_deref(), Some("Silcoon Nv 650"));
        let aqui = rende_de(&c.olha().ranking, "Nincada");
        // A vantagem cai pela metade: quem ainda não via a troca continua sem ver, mas ela não some para quem já viu.
        c.mede("Nincada", 500, 4, 1.02 * aqui, 0.0);
        assert_eq!(c.olha().advice.target.as_deref(), Some("Silcoon Nv 650"));
        assert_eq!(Planner::default().outlook(&c.history, &c.now, AGORA).advice.action, "stay");
        // Se a hunt atual passa a render mais, ela some.
        c.mede("Nincada", 500, 30, 1.1 * aqui, 0.0);
        assert_eq!(c.olha().advice.action, "stay");
    }

    #[test]
    fn hunts_empatadas_em_todos_os_niveis_nao_pagam_a_troca() {
        // Nincada e Shedinja dão o mesmo XP por abate, e a diferença entre elas é só a do cálculo.
        let mut c = Conta::nova("Charizard", 700, 705, &[("Nincada", 500), ("Shedinja", 500), ("Silcoon", 650)]);
        let o = c.olha();
        assert!(perto(rende_de(&o.ranking, "Shedinja"), rende_de(&o.ranking, "Nincada"), 0.02), "{:?}", o.ranking);
        assert_eq!((o.advice.action, o.route[0].hunt.as_str()), ("stay", "Silcoon"));
    }

    #[test]
    fn o_que_uma_conta_mede_vale_para_outra_com_pokemon_igual() {
        let mede = |mexe: &dyn Fn(&mut Conta)| {
            let mut c = Conta::nova("Charizard", 455, 458, &HUNTS).em("Spinarak", 230);
            let previsto = rende(&c.olha(), "Sunkern").kills_per_hour;
            c.now.trainer = "outra".into();
            mexe(&mut c);
            c.mede("Sunkern", 200, 40, 0.9 * previsto, 0.0);
            let igual = Conta::nova("Charizard", 455, 458, &HUNTS).now;
            c.now = Situation { hunt: c.now.hunt.clone(), ..igual };
            let o = c.olha();
            let sunkern = rende(&o, "Sunkern");
            assert_eq!((o.checked_hunts, o.check.is_none()), (0, true), "o previsto e o real são só desta conta");
            (sunkern.kills_per_hour / previsto, sunkern.source, sunkern.known_kills)
        };
        let (razao, fonte, abates) = mede(&|_| ());
        assert!(perto(razao, 0.9, 0.02) && fonte == "measured" && abates > 500, "{razao} {fonte}");
        // Outra ficha, outro golpe ou selvagens mexidos pela tipagem do dia: não dá para aproveitar.
        assert_eq!(mede(&|c| c.now.active.card = Some(Card::new(3, 1.6, 162.0, false, false))), (1.0, "calculated", 0));
        assert_eq!(mede(&|c| c.now.active.z_move = Some(ZMove { kind: 1, starter: true })).2, 0);
        const PLANTA: Type = 3;
        let mut c = Conta::nova("Charizard", 455, 458, &HUNTS);
        c.history.learn_day_type(hoje(), PLANTA);
        c.now.trainer = "outra".into();
        c.mede("Sunkern", 200, 40, 900.0, 0.0);
        c.now.trainer = "conta".into();
        assert_eq!(rende(&c.olha(), "Sunkern").known_kills, 0);
    }

    /// Uma conta com um Pikachu capturado, de número `id`, com a mesma soma de IVs e o ataque especial em `sp_atk`.
    fn pikachu(id: &str, sp_atk: f64) -> Conta {
        let resto = (126.0 - sp_atk) / 5.0;
        let split = Split { ivs: [resto, resto, resto, sp_atk, resto, resto], refine: [0.0; 6] };
        let mut c = Conta::nova("Pikachu", 700, 1_170, &VIZINHAS).em("Wurmple", 500);
        c.now.trainer = format!("conta {id}");
        c.now.active.id = id.into();
        c.now.active.card = Some(Card::new(3, 1.5, 126.0, false, false).with_split(&split));
        c
    }

    #[test]
    fn a_mesma_especie_com_outros_stats_tem_a_propria_conta() {
        let (mut a, mut c) = (pikachu("1", 31.0), pikachu("2", 6.0));
        let (de_a, de_c) = (a.olha(), c.olha());
        assert!(de_a.ranking[0].xp_per_hour > 1.1 * de_c.ranking[0].xp_per_hour, "quem tem mais ataque rende mais");
        assert!(!de_a.needs_sheet && !de_c.needs_sheet);

        // O que um mede não vale para o outro, mas vale para um gêmeo de verdade em outra conta.
        let (hunt, level) = (c.now.hunt.clone().unwrap().0, c.now.hunt.clone().unwrap().1);
        let ritmo = 1.3 * rende(&de_c, &hunt).kills_per_hour;
        c.mede(&hunt, level, 12, ritmo, 0.0);
        let mut gemeo = pikachu("3", 6.0);
        (a.history, gemeo.history) = (c.history.clone(), c.history.clone());
        assert_eq!(a.olha().ranking, de_a.ranking);
        assert!(perto(rende(&gemeo.olha(), &hunt).kills_per_hour, ritmo, 0.05));

        // Sem saber onde estão os IVs, ninguém é igual a ninguém, e o app pede a ficha.
        gemeo.now.active.card = Some(Card::new(3, 1.5, 126.0, false, false));
        let o = gemeo.olha();
        assert!(o.needs_sheet && !perto(rende(&o, &hunt).kills_per_hour, ritmo, 0.05));
    }

    #[test]
    fn dois_da_mesma_especie_na_mesma_conta_nao_dividem_medida() {
        let mut c = pikachu("1", 6.0);
        let (hunt, level) = c.now.hunt.clone().unwrap();
        let ritmo = 1.3 * rende(&c.olha(), &hunt).kills_per_hour;
        c.mede(&hunt, level, 12, ritmo, 0.0);
        let outro = pikachu("2", 31.0);
        let previsto = pikachu("2", 31.0).olha();
        c.now.active = outro.now.active;
        assert_eq!(c.olha().ranking, previsto.ranking);
        // Trocar de volta não perde o que já foi medido.
        c.now.active = pikachu("1", 6.0).now.active;
        assert!(perto(rende(&c.olha(), &hunt).kills_per_hour, ritmo, 0.05));
    }

    #[test]
    fn sem_os_ivs_uma_medida_corrige_mais_as_outras_hunts() {
        // A diferença entre o previsto e o real pode ser do ataque dele, que é o mesmo em todo lugar.
        let corrige = |sabe: bool| {
            let mut c = pikachu("1", 21.0);
            if !sabe {
                c.now.active.card = Some(Card::new(3, 1.5, 126.0, false, false));
            }
            let (hunt, level) = c.now.hunt.clone().unwrap();
            let antes = c.olha();
            c.mede(&hunt, level, 12, 1.15 * rende(&antes, &hunt).kills_per_hour, 0.0);
            let depois = c.olha();
            let outra = antes.ranking.iter().find(|h| h.hunt != hunt).unwrap();
            rende(&depois, &outra.hunt).kills_per_hour / outra.kills_per_hour
        };
        let (sabendo, sem_saber) = (corrige(true), corrige(false));
        assert!(1.0 < sabendo && sabendo + 0.01 < sem_saber && sem_saber < 1.15, "{sabendo} {sem_saber}");
    }

    #[test]
    fn poucos_abates_rapidos_demais_nao_mandam_para_uma_hunt_impossivel() {
        // Ao reabrir o app, alguns abates chegavam juntos, e ele mandava um Charizard Nv 884 para Walrein Nv 850.
        for (abates, ritmo) in [(3, 1_500.0), (6, 2_160.0), (10, 3_600.0), (40, 1_400.0)] {
            let mut c = Conta::nova("Charizard", 884, 885, &VIZINHAS);
            c.caca(hoje(), "Nincada", 500, abates, ritmo, 0.0);
            let o = c.olha();
            assert!(o.ranking.iter().all(|h| h.hunt != "Walrein") && o.advice.action != "switch", "{abates}: {:?} {:?}", o.advice, o.ranking);
        }
    }

    #[test]
    fn a_tipagem_do_dia_vale_so_ate_a_virada() {
        const INSETO: Type = 11;
        let mut c = Conta::nova("Charizard", 455, 458, &[("Spinarak", 230), ("Sunkern", 200)]);
        c.now.shielded = false;
        c.history.learn_day_type(hoje(), 0);
        let normal = rende(&c.olha(), "Spinarak").kills_per_hour;
        assert!(c.history.learn_day_type(hoje(), INSETO));
        let o = c.olha();
        assert!(rende(&o, "Spinarak").kills_per_hour < 0.9 * normal && !o.missing_day_type, "{normal} {o:?}");
        assert_eq!(o.advice.target.as_deref(), Some("Sunkern Nv 200"));
        // Com o Shield do Novato, os selvagens de hoje não ficam mais fortes.
        c.now.shielded = true;
        assert!(rende(&c.olha(), "Spinarak").kills_per_hour > 0.9 * normal);
        // Depois da virada, a tipagem é outra e o app ainda não sabe qual.
        c.now.shielded = false;
        let amanha = c.planner.outlook(&c.history, &c.now, AGORA + 12 * 3_600);
        assert!(amanha.missing_day_type && perto(rende(&amanha, "Spinarak").kills_per_hour, normal, 0.03));
    }

    #[test]
    fn hunts_que_derrubam_o_pokemon_ficam_de_fora_ate_ele_aguentar() {
        let mut c = Conta::nova("Charizard", 85, 85, &HUNTS).em("Parasect", 50);
        let o = c.olha();
        assert!(o.ranking.iter().all(|h| h.hunt != "Magneton"), "{:?}", o.ranking);
        let magneton = o.route.iter().find(|l| l.hunt == "Magneton").expect("mais forte, ele aguenta");
        assert!(magneton.at_level > 100);
        // Quem já está caindo não vai para onde batem mais forte.
        c.now.active.level = magneton.at_level;
        assert_eq!(c.olha().advice.target.as_deref(), Some("Magneton Nv 80"));
        c.mede("Parasect", 50, 5, 900.0, 200_000.0);
        c.history.records[0].exits = 2;
        assert_eq!(c.olha().advice.action, "stay");
    }

    #[test]
    fn coins_descontam_as_pocoes_e_o_que_a_pessoa_gastou() {
        let mut c = Conta::nova("Charizard", 455, 458, &HUNTS).em("Forretress", 440);
        // As medidas de verdade: 799 mil de Coins por hora em Spinarak e 89 mil de prejuízo em Forretress.
        assert!((rende(&c.olha(), "Forretress").coins_per_hour.unwrap() + 88_900.0).abs() < 200_000.0);
        assert!((rende(&c.olha(), "Spinarak").coins_per_hour.unwrap() - 799_100.0).abs() < 100_000.0);
        // Sunkern quase não machuca: não herda o gasto com poções de Forretress.
        c.mede("Forretress", 440, 8, 390.0, -88_900.0);
        assert!(perto(rende(&c.olha(), "Forretress").coins_per_hour.unwrap(), -88_900.0, 0.3));
        c.mede("Spinarak", 230, 8, 896.0, 799_100.0);
        assert!(perto(rende(&c.olha(), "Sunkern").coins_per_hour.unwrap(), 897_200.0, 0.15));
    }

    #[test]
    fn sem_o_cartao_a_forca_sai_de_uma_medida() {
        let mut c = Conta::nova("Charizard", 455, 458, &HUNTS).em("Forretress", 440);
        c.now.active.card = None;
        let o = c.olha();
        assert_eq!((o.advice.action, o.advice.title.as_str(), o.ranking.len(), o.route.len()), ("wait", "Conferindo Forretress Nv 440", 0, 0));
        c.mede("Forretress", 440, 1, 390.0, 0.0);
        let cedo = rende(&c.olha(), "Spinarak").margin;
        c.history.records.clear();
        c.mede("Forretress", 440, 8, 390.0, 0.0);
        let o = c.olha();
        assert!(perto(rende(&o, "Spinarak").kills_per_hour, 896.0, 0.1), "{:?}", o.ranking);
        assert!(rende(&o, "Spinarak").margin > 10.0 && rende(&o, "Spinarak").margin < cedo);

        // Uma hunt fácil só mostra a força mínima.
        let mut c = Conta::nova("Charizard", 455, 458, &[("Parasect", 50), ("Tangela", 50)]);
        c.now.active.card = None;
        c.mede("Parasect", 50, 8, 1_050.0, 0.0);
        assert_eq!(c.olha().advice.title, "Hunt fácil demais para comparar");
    }

    #[test]
    fn medida_muito_diferente_corrige_o_cartao() {
        let mut c = Conta::nova("Charizard", 455, 458, &HUNTS).em("Forretress", 440);
        let cartao = rende(&c.olha(), "Spinarak").clone();
        c.mede("Forretress", 440, 8, 375.0, 0.0);
        let confirma = rende(&c.olha(), "Spinarak").clone();
        assert!(perto(confirma.kills_per_hour, cartao.kills_per_hour, 0.02) && confirma.margin <= cartao.margin);
        // O disco de área não aparece nos números do cartão.
        c.history.records.clear();
        c.mede("Forretress", 440, 8, 650.0, 0.0);
        let corrige = rende(&c.olha(), "Spinarak").clone();
        assert!(corrige.kills_per_hour > 1.03 * cartao.kills_per_hour && corrige.margin > cartao.margin);
    }

    #[test]
    fn apelido_nao_esconde_a_especie() {
        let normal = Conta::nova("Charizard", 455, 458, &HUNTS).olha();
        let mut c = Conta::nova("Charizard", 455, 458, &HUNTS);
        c.now.active.name = "Fogaréu".into();
        assert_eq!(c.olha().ranking[0].kills_per_hour, normal.ranking[0].kills_per_hour);
        // Sem a espécie, sobram os tipos do cartão, e é preciso medir.
        c.now.active.species = String::new();
        c.now.active.types = vec![1, 9];
        assert_eq!(c.olha().advice.action, "wait");
        c.mede("Larvitar", 290, 3, 400.0, 0.0);
        assert!(!c.olha().ranking.is_empty());
    }

    #[test]
    fn outro_pokemon_ou_z_move_recomeca_a_conta() {
        let mut c = Conta::nova("Charizard", 300, 458, &HUNTS).em("Delibird", 320);
        let fogo = c.olha();
        c.now.active.z_move = Some(ZMove { kind: 1, starter: false });
        assert!(rende(&c.olha(), "Delibird").kills_per_hour > rende(&fogo, "Delibird").kills_per_hour);
        (c.now.active.name, c.now.active.species) = ("Gengar".into(), "Gengar".into());
        c.now.active.z_move = None;
        let gengar = c.olha();
        assert_ne!(gengar.ranking[0].hunt, fogo.ranking[0].hunt);
        assert_eq!(gengar.pokemon, "Gengar");
    }

    #[test]
    fn medida_de_versao_antiga_nao_conta() {
        // As versões até a 0.1.6 somavam o dia inteiro, sem separar a caça recente.
        let mut c = Conta::nova("Charizard", 455, 458, &HUNTS).em("Spinarak", 230);
        let antes = c.olha();
        c.mede_no_dia(hoje() - 1, "Spinarak", 230, 40, 500.0, 0.0);
        c.history.records[0].recent.clear();
        assert_eq!(c.olha(), antes);
        // Os primeiros abates de hoje não herdam a certeza dela.
        c.mede("Spinarak", 230, 1, 800.0, 0.0);
        let check = c.olha().check.unwrap();
        assert!(!check.ready && check.kills == HORDE && check.measured_margin > 10.0, "{check:?}");
    }

    /// Uma conta de verdade: depois de 3.212 abates no mesmo dia a 955 por hora, a sessão aberta no jogo
    /// mostrava 1.448 abates a 1.049 por hora. A média do dia, 982, dizia que tudo conferia.
    #[test]
    fn a_medida_acompanha_o_ritmo_de_agora() {
        let mut c = Conta::nova("Blastoise", 927, 940, &[("Numel", 500), ("Camerupt", 700), ("Nincada", 500)]);
        c.mede("Numel", 500, 3_212 / 16, 955.0, 0.0);
        c.now.active.level = 946;
        c.mede("Numel", 500, 1_448 / 16, 1_049.0, 0.0);
        c.now.active.level = 952;
        let o = c.olha();
        let check = o.check.clone().unwrap();
        let xp_h = |kills_h: f64| kills_h * xp_per_kill(500) * 5.0;
        assert!(perto(check.measured_xp, xp_h(1_049.0), 0.001) && check.pokemon_level == 946.0 && check.secs <= 3_660.0, "{check:?}");
        assert!(perto(rende(&o, "Numel").xp_per_hour, xp_h(1_049.0), 0.015), "{:?}", o.ranking);
        // Quando o ritmo muda, a medida acompanha: em 20 minutos já anda, em uma hora só vale o novo.
        c.mede("Numel", 500, 20, 1_100.0, 0.0);
        let logo = c.olha().check.unwrap().measured_xp;
        assert!(logo > xp_h(1_060.0) && logo < xp_h(1_080.0), "{logo}");
        c.mede("Numel", 500, 55, 1_100.0, 0.0);
        assert!(perto(c.olha().check.unwrap().measured_xp, xp_h(1_100.0), 0.001));
    }

    #[test]
    fn o_dia_mais_recente_vale_mais_que_os_antigos() {
        let mut c = Conta::nova("Charizard", 455, 458, &HUNTS).em("Spinarak", 230);
        c.mede_no_dia(hoje() - 5, "Spinarak", 230, 40, 600.0, 0.0);
        c.mede_no_dia(hoje() - 1, "Spinarak", 230, 10, 900.0, 0.0);
        let medido = |c: &mut Conta| c.olha().check.unwrap().measured_xp / xp_per_kill(230) / 5.0;
        assert!(perto(medido(&mut c), 900.0, 0.001));
        c.mede("Spinarak", 230, 3, 950.0, 0.0);
        assert!(perto(medido(&mut c), 950.0, 0.001));
    }

    #[test]
    fn nivel_novo_no_mapa_aposenta_a_medida_antiga_e_outland_e_uma_so() {
        let mut c = Conta::nova("Charizard", 455, 458, &HUNTS);
        c.mede("Spinarak", 220, 8, 900.0, 0.0);
        let o = c.olha();
        assert_eq!((rende(&o, "Spinarak").level, o.checked_hunts), (230, 0));

        let mut c = Conta::nova("Charizard", 455, 458, &[("Dragonite", 150), ("Sunkern", 200)]).em("Dragonite · Outland 3", 150);
        let o = c.olha();
        assert_eq!(o.ranking.len(), 2, "{:?}", o.ranking);
        assert!(o.advice.reason.contains("Dragonite · Outland 3 Nv 150"), "{}", o.advice.reason);
    }

    #[test]
    fn avisa_antes_e_na_hora_uma_vez_cada() {
        let mut c = Conta::nova("Charizard", 455, 458, &HUNTS).em("Sunkern", 200);
        let o = c.olha();
        assert_eq!(c.planner.notice(&o, AGORA), None, "ainda faltam horas");
        let troca = o.route[0].at_level;
        c.now.active.level = troca - 1;
        c.now.active.progress = 0.2;
        let o = c.olha();
        let aviso = c.planner.notice(&o, AGORA).unwrap();
        assert!(aviso.title.contains("chegando") && aviso.text.contains("Forretress Nv 440 passa a render mais"), "{aviso:?}");
        assert!(aviso.text.contains(&format!("no Nv {troca} do Charizard")), "{aviso:?}");
        assert_eq!(c.planner.notice(&o, AGORA), None);

        c.now.active.level = troca;
        let o = c.olha();
        assert_eq!(c.planner.notice(&o, AGORA), None, "espera a recomendação se manter");
        let aviso = c.planner.notice(&o, AGORA + 60).unwrap();
        assert!(aviso.title.contains("Hora de trocar") && aviso.text.contains("Forretress Nv 440"), "{aviso:?}");
        assert_eq!(c.planner.notice(&o, AGORA + 90), None);
        assert!(c.planner.notice(&o, AGORA + 86_400).is_some(), "no outro dia, lembra de novo");
    }
}
