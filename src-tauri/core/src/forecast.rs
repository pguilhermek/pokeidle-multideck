//! Quanto uma hunt deve render, pelas fórmulas de combate que o jogo publica na Poképédia.
//!
//! Só falta um dado: a força do Pokemon da pessoa (qualidade, IVs, TMs). Ela sai da hunt em que ele já
//! foi medido: é a força que faz a luta simulada ter o mesmo ritmo de abates da luta de verdade. Com
//! ela, dá para simular qualquer outra hunt.
use std::collections::HashMap;
use std::sync::OnceLock;

/// Dados públicos do jogo: nome;tipos;hp,atk,def,spAtk,spDef,speed;golpes
///
/// Cada tipo é uma letra, na ordem de `TYPES`. Um golpe é tipo + p (físico) ou s (especial) + poder.
const DEX: &str = include_str!("dex.txt");

/// Código do jogo e nome em português.
const TYPES: [(&str, &str); 18] = [
    ("NORMAL", "Normal"), ("FIRE", "Fogo"), ("WATER", "Água"), ("GRASS", "Planta"), ("ELECTRIC", "Elétrico"),
    ("ICE", "Gelo"), ("FIGHTING", "Lutador"), ("POISON", "Veneno"), ("GROUND", "Terra"), ("FLYING", "Voador"),
    ("PSYCHIC", "Psíquico"), ("BUG", "Inseto"), ("ROCK", "Pedra"), ("GHOST", "Fantasma"), ("DRAGON", "Dragão"),
    ("DARK", "Sombrio"), ("STEEL", "Aço"), ("FAIRY", "Fada"),
];

/// Dano de quem ataca (linha) em quem defende (coluna), na ordem de `TYPES`; 5 é metade.
const CHART: [&[u8; 18]; 18] = [
    b"111111111111501151", // NORMAL
    b"155212111112515121", // FIRE
    b"125511112111215111", // WATER
    b"152511152515215151", // GRASS
    b"112551110211115111", // ELECTRIC
    b"155215112211112151", // ICE
    b"211112151555201225", // FIGHTING
    b"111211155111551102", // POISON
    b"121521121015211121", // GROUND
    b"111251211112511151", // FLYING
    b"111111221151111051", // PSYCHIC
    b"151211551521151255", // BUG
    b"121112515212111151", // ROCK
    b"011111111121121511", // GHOST
    b"111111111111112150", // DRAGON
    b"111111511121121515", // DARK
    b"155152111111211152", // STEEL
    b"151111251111112251", // FAIRY
];

const STAB: f64 = 1.5;
/// O dano varia de 85% a 100%.
const AVERAGE_ROLL: f64 = 0.925;
/// IVs vão de 0 a 31.
const AVERAGE_IV: f64 = 16.0;
/// O tipo do dia dobra ataque, defesa e HP.
const DAY_BOOST: f64 = 2.0;
/// Segundos entre um selvagem e o próximo. O jogo usa o mesmo ritmo de hordas em todas as hunts.
const WALK_SECS: f64 = 2.9;
const BETWEEN_MOVES_SECS: f64 = 0.9;
const BASIC_POWER: f64 = 30.0;
const BASIC_SECS: f64 = 2.0;
const SIMULATED_KILLS: usize = 60;
/// Quem precisa de mais golpes que isto para um abate não tem como caçar ali.
const MAX_HITS: usize = 100;

pub type Type = usize;

/// Reconhece o tipo pelo código do jogo ou pelo nome em português.
pub fn type_from_label(label: &str) -> Option<Type> {
    let label = label.trim().to_lowercase();
    TYPES.iter().position(|(code, name)| code.to_lowercase() == label || name.to_lowercase() == label)
}

#[derive(Debug, Clone)]
struct Move {
    kind: Type,
    physical: bool,
    power: f64,
}

#[derive(Debug, Clone)]
pub struct Species {
    types: Vec<Type>,
    hp: f64,
    atk: f64,
    def: f64,
    sp_atk: f64,
    sp_def: f64,
    moves: Vec<Move>,
}

fn parse_species(line: &str) -> Option<(String, Species)> {
    let letter = |b: u8| b.checked_sub(b'A').map(Type::from).filter(|t| *t < TYPES.len());
    let mut fields = line.split(';');
    let name = fields.next()?.to_lowercase();
    let types = fields.next()?.bytes().map(letter).collect::<Option<Vec<_>>>()?;
    let stats: Vec<f64> = fields.next()?.split(',').filter_map(|n| n.parse().ok()).collect();
    let &[hp, atk, def, sp_atk, sp_def, _speed] = stats.as_slice() else { return None };
    let moves = fields.next()?.split_whitespace().map(|m| {
        let bytes = m.as_bytes();
        Some(Move { kind: letter(bytes[0])?, physical: bytes[1] == b'p', power: m[2..].parse().ok()? })
    });
    Some((name, Species { types, hp, atk, def, sp_atk, sp_def, moves: moves.collect::<Option<Vec<_>>>()? }))
}

/// Espécie pelo nome que a página mostra, como "✨ Shiny Larvitar" ou "Dragonite · Outland 2".
pub fn species(name: &str) -> Option<&'static Species> {
    static ALL: OnceLock<HashMap<String, Species>> = OnceLock::new();
    let all = ALL.get_or_init(|| DEX.lines().filter_map(parse_species).collect());
    let name = name.split(" · ").next()?.trim_start_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    all.get(&name).or_else(|| all.get(name.strip_prefix("shiny ")?))
}

/// Pokemon com nome próprio: supõe golpes comuns dos tipos que o cartão dele mostra.
pub fn unnamed(types: &[Type]) -> Option<Species> {
    if types.is_empty() {
        return None;
    }
    let moves = types.iter().flat_map(|&kind| [40.0, 60.0, 80.0, 100.0, 120.0].map(|power| Move { kind, physical: true, power }));
    let s = 90.0;
    Some(Species { types: types.to_vec(), hp: s, atk: s, def: s, sp_atk: s, sp_def: s, moves: moves.collect() })
}

/// Selvagens de uma hunt e as condições em que se caça nela.
pub struct Ground<'a> {
    pub wild: &'a [&'a Species],
    pub level: u32,
    pub day_type: Option<Type>,
    /// Shield do Novato: a tipagem do dia fortalece só os Pokemon da pessoa, não os selvagens.
    pub shielded: bool,
}

impl Ground<'_> {
    fn wild_boost(&self, wild: &Species) -> f64 {
        if self.shielded { 1.0 } else { day_boost(wild, self.day_type) }
    }
}

/// O Shield do Novato vale abaixo do nível do meio dos veteranos, que o jogo recalcula todo dia e só mostra
/// em uma janela. Em 17/11/2026 era 1.160, e ele só tem subido.
const SHIELD_LEVEL: u32 = 1_160;

pub fn is_shielded(trainer_level: u32) -> bool {
    trainer_level < SHIELD_LEVEL
}

fn day_boost(s: &Species, day_type: Option<Type>) -> f64 {
    if day_type.is_some_and(|t| s.types.contains(&t)) { DAY_BOOST } else { 1.0 }
}

fn stat(base: f64, level: u32) -> f64 {
    (base + 2.0 * AVERAGE_IV) * f64::from(level) / 100.0
}

/// Nas hunts o jogo aumenta tanto a vantagem quanto a desvantagem de tipo.
fn effectiveness(attack: Type, defender: &[Type]) -> f64 {
    let v: f64 = defender.iter().map(|&d| match CHART[attack][d] { b'0' => 0.0, b'5' => 0.5, b'2' => 2.0, _ => 1.0 }).product();
    match v {
        v if v > 1.0 => 1.0 + (v - 1.0) * 1.5,
        v if v > 0.0 && v < 1.0 => v / 1.5,
        v => v,
    }
}

/// Tempo de recarga de um golpe, em segundos.
fn cooldown(power: f64) -> f64 {
    if power <= 100.0 { 10.0 + (power.max(15.0) - 15.0) * 20.0 / 85.0 } else { 30.0 + (power - 100.0) * 30.0 / 500.0 }
}

/// Abates por hora de `me` com uma força. Usa sempre o golpe pronto que tira mais HP, como o jogo.
fn kills_per_hour(me: &Species, strength: f64, ground: &Ground) -> f64 {
    let strength = strength * day_boost(me, ground.day_type);
    struct Target {
        hp: f64,
        hits: Vec<f64>,
        basic: f64,
    }
    let targets: Vec<Target> = ground.wild.iter().map(|w| {
        let boost = ground.wild_boost(w);
        let hit = |kind: Type, physical: bool, power: f64| {
            let (atk, def) = if physical { (me.atk, w.def) } else { (me.sp_atk, w.sp_def) };
            let stab = if me.types.contains(&kind) { STAB } else { 1.0 };
            let force = strength * (atk + 2.0 * AVERAGE_IV) * power / (stat(def, ground.level) * boost);
            (force / 50.0 + 2.0) * stab * effectiveness(kind, &w.types) * AVERAGE_ROLL
        };
        Target {
            hp: 5.0 * (stat(w.hp, ground.level) * 12.0).round().max(24.0) * boost,
            hits: me.moves.iter().map(|m| hit(m.kind, m.physical, m.power)).collect(),
            basic: me.types.iter().map(|&t| hit(t, true, BASIC_POWER)).find(|d| *d > 0.0).unwrap_or(0.0),
        }
    }).collect();
    if targets.is_empty() {
        return 0.0;
    }

    let mut ready = vec![0.0_f64; me.moves.len()];
    let (mut now, mut next_action, mut basic_ready) = (0.0_f64, 0.0_f64, 0.0_f64);
    for kill in 0..SIMULATED_KILLS {
        let target = &targets[kill % targets.len()];
        now = (now + WALK_SECS).max(next_action);
        let mut hp = target.hp;
        for hits in 1.. {
            if hits > MAX_HITS {
                return 0.0;
            }
            let strongest = (0..ready.len())
                .filter(|&i| ready[i] <= now && target.hits[i] > 0.0)
                .max_by(|&a, &b| target.hits[a].total_cmp(&target.hits[b]));
            if let Some(i) = strongest {
                hp -= target.hits[i];
                ready[i] = now + cooldown(me.moves[i].power);
                next_action = now + BETWEEN_MOVES_SECS;
            } else if basic_ready <= now {
                hp -= target.basic;
                basic_ready = now + BASIC_SECS;
                next_action = now + BETWEEN_MOVES_SECS;
            } else {
                next_action = ready.iter().copied().filter(|r| *r > now).fold(basic_ready, f64::min);
            }
            if hp <= 0.0 {
                break;
            }
            now = next_action;
        }
    }
    SIMULATED_KILLS as f64 * 3600.0 / now
}

/// O Pokemon da pessoa, com a força descoberta em uma hunt já medida.
pub struct Fighter<'a> {
    me: &'a Species,
    strength: f64,
    /// Ritmo medido dividido pelo simulado: diferente de 1 só quando a medida passa do que a simulação alcança.
    scale: f64,
}

impl<'a> Fighter<'a> {
    pub fn from_measure(me: &'a Species, ground: &Ground, kills_h: f64) -> Option<Self> {
        let (mut low, mut high) = (1e-3_f64, 1e6_f64);
        for _ in 0..50 {
            let middle = (low * high).sqrt();
            if kills_per_hour(me, middle, ground) < kills_h { low = middle } else { high = middle }
        }
        let simulated = kills_per_hour(me, high, ground);
        (simulated > 0.0 && kills_h > 0.0).then(|| Fighter { me, strength: high, scale: kills_h / simulated })
    }

    pub fn kills_per_hour(&self, ground: &Ground) -> f64 {
        self.scale * kills_per_hour(self.me, self.strength, ground)
    }
}

/// Força com que os selvagens de uma hunt batem em `me`. Serve para comparar uma hunt com outra.
pub fn danger(me: &Species, ground: &Ground) -> f64 {
    let level = f64::from(ground.level);
    let total: f64 = ground.wild.iter().map(|w| {
        let best = w.types.iter().map(|&t| effectiveness(t, &me.types)).fold(0.0, f64::max);
        let atk = (stat(w.atk, ground.level) / (me.def + 32.0)).max(stat(w.sp_atk, ground.level) / (me.sp_def + 32.0));
        (2.0 * level / 5.0 + 2.0) * atk * best * ground.wild_boost(w)
    }).sum();
    total / ground.wild.len().max(1) as f64
}

/// Quanto o Pokemon apanha em uma hora, para comparar o gasto com poções de uma hunt com o de outra.
/// Andando até o próximo selvagem ele não apanha.
pub fn wear(me: &Species, ground: &Ground, kills_h: f64) -> f64 {
    danger(me, ground) * (3600.0 - kills_h * WALK_SECS).max(180.0)
}

/// XP de treinador por abate, sem bônus. Depende só do nível da hunt.
pub fn xp_per_kill(level: u32) -> f64 {
    let n = f64::from(level);
    if level <= 150 { (0.6 * n * n).floor() + 8.0 } else { (13_500.0 * (n / 150.0).powf(1.25)).round() }
}

/// Coins por abate, em média: o que cai direto e o que se vende dos drops.
pub fn coins_per_kill(level: u32) -> f64 {
    let exponent = (6000.0_f64 / 36.0).ln() / 5000.0_f64.ln();
    (36.0 * f64::from(level).powf(exponent)).round() * 1.15
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ground<'a>(wild: &'a [&'a Species], level: u32) -> Ground<'a> {
        Ground { wild, level, day_type: None, shielded: false }
    }

    #[test]
    fn a_tabela_inteira_e_lida() {
        assert_eq!(DEX.lines().filter_map(parse_species).count(), DEX.lines().count());
        for nome in ["Larvitar", "Dragonite · Outland 2", "✨ Shiny Larvitar", "MR. MIME", "Ancient Pupitar"] {
            assert!(species(nome).is_some(), "{nome}");
        }
        assert!(species("Meu Bichinho").is_none());
        assert_eq!((type_from_label("PEDRA"), type_from_label("rock"), type_from_label("poder")), (Some(12), Some(12), None));
    }

    #[test]
    fn xp_por_abate_bate_com_uma_sessao_de_verdade() {
        // Larvitar Nv 290, 67 abates com +348,3% de bônus: o jogo mostrou 9.243.588.
        let xp = 67.0 * xp_per_kill(290) * 4.483;
        assert!((xp / 9_243_588.0 - 1.0).abs() < 0.001, "{xp}");
    }

    #[test]
    fn vantagem_de_tipo_e_maior_nas_hunts() {
        let (agua, eletrico, terra) = (2, 4, 8);
        let larvitar = &species("Larvitar").unwrap().types;
        assert_eq!(effectiveness(agua, larvitar), 5.5, "4x vira 5,5x");
        assert_eq!(effectiveness(eletrico, larvitar), 0.0);
        assert!((effectiveness(terra, &[3]) - 0.5 / 1.5).abs() < 1e-9);
    }

    #[test]
    fn chega_perto_da_previsao_do_proprio_jogo() {
        // Para o mesmo Pokemon, a Melhor hunt do jogo previu 1058 abates/h em Ancient Pupitar Nv 150 e
        // 761 em Larvitar Nv 290.
        let (pupitar, larvitar) = ([species("Ancient Pupitar").unwrap()], [species("Larvitar").unwrap()]);
        for nome in ["Tyranitar", "Charizard", "Gengar", "Dragonite", "Blastoise", "Machamp"] {
            let me = species(nome).unwrap();
            let f = Fighter::from_measure(me, &ground(&pupitar, 150), 1058.0).unwrap();
            let k = f.kills_per_hour(&ground(&larvitar, 290));
            assert!((0.8..1.1).contains(&(k / 761.0)), "{nome}: {k:.0}");
        }
    }

    #[test]
    fn a_hunt_de_origem_volta_ao_ritmo_medido() {
        let larvitar = [species("Larvitar").unwrap()];
        for medido in [120.0, 506.0, 1_100.0, 2_000.0] {
            let f = Fighter::from_measure(species("Tyranitar").unwrap(), &ground(&larvitar, 290), medido).unwrap();
            let volta = f.kills_per_hour(&ground(&larvitar, 290));
            assert!((volta / medido - 1.0).abs() < 0.02, "{medido} virou {volta}");
        }
    }

    #[test]
    fn selvagem_do_tipo_do_dia_demora_mais() {
        let (larvitar, pedra) = ([species("Larvitar").unwrap()], 12);
        let me = species("Blastoise").unwrap();
        let f = Fighter::from_measure(me, &ground(&larvitar, 290), 400.0).unwrap();
        let no_dia = Ground { wild: &larvitar, level: 290, day_type: Some(pedra), shielded: false };
        assert!(f.kills_per_hour(&no_dia) < 0.6 * 400.0);
        assert!(danger(me, &no_dia) > 1.9 * danger(me, &ground(&larvitar, 290)));
        // Com o Shield do Novato, o selvagem fica normal, mas o Pokemon da pessoa segue 2x.
        let protegido = Ground { shielded: true, ..no_dia };
        assert!((f.kills_per_hour(&protegido) / 400.0 - 1.0).abs() < 0.02);
        let tyranitar = species("Tyranitar").unwrap();
        let f = Fighter::from_measure(tyranitar, &ground(&larvitar, 290), 400.0).unwrap();
        assert!(f.kills_per_hour(&protegido) > 1.3 * 400.0);
    }

    #[test]
    fn golpes_sem_efeito_nao_matam() {
        let gengar = [species("Gengar").unwrap()];
        let normal = unnamed(&[0]).unwrap();
        assert_eq!(kills_per_hour(&normal, 1e6, &ground(&gengar, 100)), 0.0);
        assert!(Fighter::from_measure(&normal, &ground(&gengar, 100), 300.0).is_none());
        assert!(unnamed(&[]).is_none());
    }
}
