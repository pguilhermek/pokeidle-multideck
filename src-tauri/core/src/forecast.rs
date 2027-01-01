//! Quanto uma hunt deve render: o app simula a luta com as fórmulas do jogo.
//!
//! Dano, atributos e tempos de golpe estão na Poképédia. XP e Coins por abate estão no arquivo público do
//! site que calcula o preço de venda. A força do Pokemon sai do cartão dele (nível, IV, qualidade e
//! potência). Quando o cartão não basta, ela sai de uma hunt já medida: é a força que faz a luta simulada
//! ter o mesmo ritmo da luta de verdade.
use serde::Serialize;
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

/// Quanto cada potência, de P1 a P5, multiplica os atributos.
pub const POTENCY: [f64; 5] = [1.0, 1.05, 1.1, 1.25, 2.0];

const STAB: f64 = 1.5;
/// O dano varia de 85% a 100%.
const LOWEST_ROLL: f64 = 0.85;
const AVERAGE_ROLL: f64 = 0.925;
/// IVs vão de 1 a 32 em cada um dos 6 atributos.
const AVERAGE_IV: f64 = 16.0;
const MAX_IV: f64 = 32.0;
/// O tipo do dia dobra ataque, defesa e HP.
const DAY_BOOST: f64 = 2.0;
/// Segundos entre um selvagem e o próximo. O jogo usa o mesmo ritmo de hordas em todas as hunts. Com este
/// valor, a conta feita só com o cartão chega mais perto das 7 hunts medidas em contas de verdade.
pub const WALK_SECS: f64 = 3.1;
const BASIC_POWER: f64 = 30.0;
/// O selvagem espera pelo menos isto entre dois golpes, e cada um tira 1,8 vez o dano normal.
const WILD_BETWEEN_MOVES_SECS: f64 = 1.4;
const WILD_DAMAGE: f64 = 1.8;
const SIMULATED_KILLS: usize = 400;
/// Quem precisa de mais golpes que isto para um abate não tem como caçar ali.
const MAX_HITS: usize = 100;

pub type Type = usize;

/// Reconhece o tipo pelo código do jogo ou pelo nome em português.
pub fn type_from_label(label: &str) -> Option<Type> {
    let label = label.trim().to_lowercase();
    TYPES.iter().position(|(code, name)| code.to_lowercase() == label || name.to_lowercase() == label)
}

/// Nome em português.
pub fn type_name(kind: Type) -> &'static str {
    TYPES[kind].1
}

#[derive(Debug, Clone, PartialEq)]
struct Move {
    kind: Type,
    physical: bool,
    power: f64,
    /// Tempo de recarga, em segundos.
    recharge: f64,
}

impl Move {
    fn new(kind: Type, physical: bool, power: f64) -> Self {
        let recharge = if power <= 100.0 { 10.0 + (power.max(15.0) - 15.0) * 20.0 / 85.0 } else { 30.0 + (power - 100.0) * 30.0 / 500.0 };
        Move { kind, physical, power, recharge }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Species {
    types: Vec<Type>,
    hp: f64,
    atk: f64,
    def: f64,
    sp_atk: f64,
    sp_def: f64,
    speed: f64,
    moves: Vec<Move>,
}

impl Species {
    pub fn has_type(&self, kind: Type) -> bool {
        self.types.contains(&kind)
    }

    /// hp, atk, def, spAtk, spDef, speed.
    pub fn base_stats(&self) -> [f64; 6] {
        [self.hp, self.atk, self.def, self.sp_atk, self.sp_def, self.speed]
    }
}

fn parse_species(line: &str) -> Option<(String, Species)> {
    let letter = |b: u8| b.checked_sub(b'A').map(Type::from).filter(|t| *t < TYPES.len());
    let mut fields = line.split(';');
    let name = fields.next()?.to_lowercase();
    let types = fields.next()?.bytes().map(letter).collect::<Option<Vec<_>>>()?;
    let stats: Vec<f64> = fields.next()?.split(',').filter_map(|n| n.parse().ok()).collect();
    let &[hp, atk, def, sp_atk, sp_def, speed] = stats.as_slice() else { return None };
    let moves = fields.next()?.split_whitespace().map(|m| {
        let bytes = m.as_bytes();
        Some(Move::new(letter(bytes[0])?, bytes[1] == b'p', m[2..].parse().ok()?))
    });
    Some((name, Species { types, hp, atk, def, sp_atk, sp_def, speed, moves: moves.collect::<Option<Vec<_>>>()? }))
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
    let moves = types.iter().flat_map(|&kind| [40.0, 60.0, 80.0, 100.0, 120.0].map(|power| Move::new(kind, true, power)));
    let s = 90.0;
    Some(Species { types: types.to_vec(), hp: s, atk: s, def: s, sp_atk: s, sp_def: s, speed: s, moves: moves.collect() })
}

/// Golpe ensinado por Z-Move. O do inicial tem metade do poder.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ZMove {
    pub kind: Type,
    pub starter: bool,
}

impl Species {
    /// A pessoa escolhe se o golpe é físico ou especial, e o cartão não mostra: supõe a melhor escolha.
    pub fn with_z_move(mut self, z: ZMove) -> Self {
        let power = if z.starter { 1_400.0 } else { 2_800.0 };
        self.moves.push(Move { kind: z.kind, physical: self.atk > self.sp_atk, power, recharge: 60.0 });
        self
    }
}

/// Selvagens de uma hunt e as condições em que se caça nela.
pub struct Ground {
    pub wild: Vec<&'static Species>,
    pub level: u32,
    pub day_type: Option<Type>,
    /// Shield do Novato: a tipagem do dia fortalece só os Pokemon da pessoa, não os selvagens.
    pub shielded: bool,
}

impl Ground {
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

fn multiplier(attack: Type, defender: Type) -> f64 {
    match CHART[attack][defender] { b'0' => 0.0, b'5' => 0.5, b'2' => 2.0, _ => 1.0 }
}

/// Tabela de tipos pelos códigos do jogo: atacante, defensor e multiplicador.
pub fn type_chart() -> HashMap<&'static str, HashMap<&'static str, f64>> {
    let row = |a| TYPES.iter().enumerate().map(|(d, (code, _))| (*code, multiplier(a, d))).collect();
    TYPES.iter().enumerate().map(|(a, (code, _))| (*code, row(a))).collect()
}

/// Nas hunts o jogo aumenta tanto a vantagem quanto a desvantagem de tipo.
fn effectiveness(attack: Type, defender: &[Type]) -> f64 {
    let v: f64 = defender.iter().map(|&d| multiplier(attack, d)).product();
    match v {
        v if v > 1.0 => 1.0 + (v - 1.0) * 1.5,
        v if v > 0.0 && v < 1.0 => v / 1.5,
        v => v,
    }
}

/// O que o cartão do Pokemon mostra sobre a força dele.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Card {
    /// Quanto qualidade, potência, shiny e lendário multiplicam ataque e defesa.
    power: f64,
    /// O mesmo para o HP, em que a qualidade pesa mais.
    hp_power: f64,
    /// IV médio por atributo.
    iv: f64,
}

impl Card {
    /// Identifica o cartão no histórico.
    pub fn key(&self) -> String {
        format!("{:.4} {:.4} {:.2}", self.power, self.hp_power, self.iv)
    }

    /// `potency` vai de 1 a 5 e `total_iv` soma os 6 atributos.
    pub fn new(potency: usize, quality: f64, total_iv: f64, shiny: bool, legendary: bool) -> Self {
        let potency = POTENCY[potency.clamp(1, 5) - 1];
        let birth = potency * if shiny { 3.0 } else { 1.0 } * if legendary { 4.0 } else { 1.0 };
        Card { power: quality.powf(0.8) * birth, hp_power: quality.powf(0.95) * birth, iv: (total_iv / 6.0).min(MAX_IV) }
    }
}

/// O Pokemon da pessoa.
#[derive(Debug, Clone, PartialEq)]
pub struct Fighter {
    me: Species,
    level: f64,
    card: Card,
    /// Ritmo medido dividido pelo simulado: diferente de 1 só quando a medida passa do que a simulação alcança.
    scale: f64,
}

impl Fighter {
    pub fn from_card(me: Species, level: f64, card: Card) -> Self {
        Fighter { me, level, card, scale: 1.0 }
    }

    /// Descobre a força pelo ritmo em uma hunt já medida.
    pub fn from_measure(me: Species, level: f64, ground: &Ground, kills_h: f64) -> Option<Self> {
        let with = |power: f64| Self::from_card(me.clone(), level, Card { power, hp_power: power, iv: AVERAGE_IV });
        let (mut low, mut high) = (1e-3_f64, 1e6_f64);
        for _ in 0..30 {
            let middle = (low * high).sqrt();
            if with(middle).kills_per_hour(ground) < kills_h { low = middle } else { high = middle }
        }
        let found = with(high);
        let simulated = found.kills_per_hour(ground);
        (level > 0.0 && simulated > 0.0 && kills_h > 0.0).then(|| Fighter { scale: kills_h / simulated, ..found })
    }

    pub fn is_same_species(&self, me: &Species) -> bool {
        self.me == *me
    }

    /// O mesmo Pokemon em outro nível.
    pub fn at_level(&self, level: f64) -> Self {
        Fighter { level, ..self.clone() }
    }

    /// A tipagem do dia muda a luta em uma hunt só se vale para este Pokemon ou para os selvagens de lá.
    pub fn is_changed_by(&self, day_type: Type, ground: &Ground) -> bool {
        self.me.types.contains(&day_type) || !ground.shielded && ground.wild.iter().any(|w| w.types.contains(&day_type))
    }

    /// Atributo sem a qualidade e a potência, que no HP pesam de outro jeito.
    fn base_stat(&self, base: f64, day_type: Option<Type>) -> f64 {
        (base + 2.0 * self.card.iv) * self.level / 100.0 * day_boost(&self.me, day_type)
    }

    fn stat(&self, base: f64, day_type: Option<Type>) -> f64 {
        self.base_stat(base, day_type) * self.card.power
    }

    /// Simula a luta. O Pokemon usa sempre o golpe pronto que tira mais HP, como no jogo.
    pub fn kills_per_hour(&self, ground: &Ground) -> f64 {
        struct Target {
            hp: f64,
            /// Golpes que funcionam nele, do que tira mais HP para o que tira menos: qual e quanto.
            hits: Vec<(usize, f64)>,
            basic: f64,
        }
        let me = &self.me;
        let (atk, sp_atk) = (self.stat(me.atk, ground.day_type), self.stat(me.sp_atk, ground.day_type));
        let targets: Vec<Target> = ground.wild.iter().map(|w| {
            let boost = ground.wild_boost(w);
            let hit = |kind: Type, physical: bool, power: f64| {
                let ratio = if physical { atk / stat(w.def, ground.level) } else { sp_atk / stat(w.sp_def, ground.level) };
                damage(self.level, power, ratio / boost, kind, me, w)
            };
            let mut hits: Vec<(usize, f64)> = me.moves.iter().map(|m| hit(m.kind, m.physical, m.power)).enumerate().collect();
            hits.retain(|h| h.1 > 0.0);
            hits.sort_by(|a, b| b.1.total_cmp(&a.1));
            Target {
                hp: 5.0 * (stat(w.hp, ground.level) * 12.0).round().max(24.0) * boost,
                hits,
                basic: me.types.iter().map(|&t| hit(t, true, BASIC_POWER)).find(|d| *d > 0.0).unwrap_or(0.0),
            }
        }).collect();
        if targets.is_empty() {
            return 0.0;
        }

        // O IV de velocidade encurta as esperas. O cartão só mostra a soma, então vale a média.
        let iv = self.card.iv;
        let between_moves = (0.9 - 0.01 * iv).max(0.4);
        let basic_secs = 2.0 - 0.01 * iv;
        let recharge = 1.0 - (me.speed / 20.0).min(6.0 + (me.speed - 120.0).max(0.0) / 40.0).min(7.0) / 100.0 * iv / MAX_IV;

        let mut ready = vec![0.0_f64; me.moves.len()];
        let (mut now, mut next_action, mut basic_ready) = (0.0_f64, 0.0_f64, 0.0_f64);
        // Sorteio do dano que não muda de uma conta para outra, para o resultado crescer liso com o nível.
        let mut dice = 0.5_f64;
        for kill in 0..SIMULATED_KILLS {
            let target = &targets[kill % targets.len()];
            now = (now + WALK_SECS).max(next_action);
            let mut hp = target.hp;
            for hits in 1.. {
                if hits > MAX_HITS {
                    return 0.0;
                }
                dice = (dice + 0.618_033_988_749_895).fract();
                let roll = (LOWEST_ROLL + (1.0 - LOWEST_ROLL) * dice) / AVERAGE_ROLL;
                if let Some(&(i, damage)) = target.hits.iter().find(|h| ready[h.0] <= now) {
                    hp -= damage * roll;
                    ready[i] = now + me.moves[i].recharge * recharge;
                    next_action = now + between_moves;
                } else if basic_ready <= now {
                    hp -= target.basic * roll;
                    basic_ready = now + basic_secs;
                    next_action = now + between_moves;
                } else {
                    next_action = ready.iter().copied().filter(|r| *r > now).fold(basic_ready, f64::min);
                }
                if hp <= 0.0 {
                    break;
                }
                now = next_action;
            }
        }
        self.scale * SIMULATED_KILLS as f64 * 3600.0 / now
    }

    /// HP cheio na luta.
    pub fn max_hp(&self, day_type: Option<Type>) -> f64 {
        12.0 * self.base_stat(self.me.hp, day_type) * self.card.hp_power
    }

    /// O quanto ele apanha em uma hunt em que faz `kills_h` abates por hora.
    pub fn toll(&self, ground: &Ground, kills_h: f64) -> Toll {
        let me = &self.me;
        let hp = self.max_hp(ground.day_type);
        // Andando até o próximo selvagem ele não apanha.
        let hits = (3600.0 / kills_h - WALK_SECS).max(0.0) / WILD_BETWEEN_MOVES_SECS;
        let mut toll = Toll::default();
        for w in &ground.wild {
            let boost = ground.wild_boost(w);
            let hit = |kind: Type, physical: bool, power: f64| {
                let (atk, def) = if physical { (w.atk, me.def) } else { (w.sp_atk, me.sp_def) };
                let ratio = stat(atk, ground.level) * boost / self.stat(def, ground.day_type);
                WILD_DAMAGE * damage(f64::from(ground.level), power, ratio, kind, w, me)
            };
            let mut moves: Vec<f64> = w.moves.iter().map(|m| hit(m.kind, m.physical, m.power)).collect();
            moves.extend(w.types.iter().map(|&t| hit(t, true, BASIC_POWER)).find(|d| *d > 0.0));
            moves.sort_by(|a, b| b.total_cmp(a));
            // Ele também começa pelo golpe mais forte e não repete enquanto o golpe recarrega.
            let lost: f64 = moves.iter().enumerate().map(|(i, d)| d * (hits - i as f64).clamp(0.0, 1.0)).sum();
            toll.hp_per_kill += lost / ground.wild.len() as f64;
            toll.worst_hit = toll.worst_hit.max(moves.first().map_or(0.0, |d| d / hp));
        }
        toll.share_per_kill = toll.hp_per_kill / hp;
        toll
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Toll {
    /// HP perdido em cada abate, em média.
    pub hp_per_kill: f64,
    /// O mesmo, em partes do HP cheio do Pokemon.
    pub share_per_kill: f64,
    /// Maior golpe que ele pode levar, em partes do HP cheio.
    pub worst_hit: f64,
}

impl Toll {
    /// Ele cairia tanto que o rendimento calculado não valeria nada.
    pub fn is_deadly(&self) -> bool {
        self.worst_hit >= 0.5 || self.share_per_kill >= 1.0
    }
}

fn damage(level: f64, power: f64, atk_by_def: f64, kind: Type, attacker: &Species, defender: &Species) -> f64 {
    let stab = if attacker.types.contains(&kind) { STAB } else { 1.0 };
    ((2.0 * level / 5.0 + 2.0) * power * atk_by_def / 50.0 + 2.0) * stab * effectiveness(kind, &defender.types) * AVERAGE_ROLL
}

/// XP de treinador por abate, sem bônus. Depende só do nível da hunt.
pub fn xp_per_kill(level: u32) -> f64 {
    let n = f64::from(level);
    if level <= 150 { (0.6 * n * n).floor() + 8.0 } else { (13_500.0 * (n / 150.0).powf(1.25)).round() }
}

/// XP que um Pokemon ou treinador soma até chegar a um nível.
pub fn total_xp(level: f64) -> f64 {
    (50.0 / 3.0 * (level.powi(3) - 6.0 * level.powi(2) + 17.0 * level - 12.0)).max(0.0)
}

/// Coins que cada abate paga na hora.
pub fn gold_per_kill(level: u32) -> f64 {
    let exponent = (6000.0_f64 / 36.0).ln() / 5000.0_f64.ln();
    (36.0 * f64::from(level).powf(exponent)).round()
}

/// Coins por abate, em média: o que cai direto e o que se vende dos drops.
pub fn coins_per_kill(level: u32) -> f64 {
    gold_per_kill(level) * 1.15
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ground(wild: &str, level: u32) -> Ground {
        Ground { wild: vec![species(wild).unwrap()], level, day_type: None, shielded: false }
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

    const VENENO: Type = 7;

    /// Hunts que contas de verdade mediram com o Shield do Novato: o Pokemon e o nível dele, a hunt, e os
    /// abates por hora. Os cartões mostravam "P2 IV 162 Q 1,600". As cinco últimas foram em um dia Sombrio, que
    /// nelas não muda nada, como o de Veneno das outras. As quatro últimas são de seis horas de caça cada.
    const MEDIDAS: [(&str, u32, &str, u32, f64); 12] = [
        ("Blastoise", 560, "Larvitar", 290, 967.0),
        ("Charizard", 457, "Spinarak", 230, 923.0),
        ("Charizard", 454, "Forretress", 440, 390.0),
        ("Charizard", 460, "Sunkern", 200, 996.0),
        ("Blastoise", 381, "Larvitar", 290, 719.0),
        ("Blastoise", 381, "Slugma", 230, 740.0),
        ("Charizard", 84, "Parasect", 50, 823.0),
        ("Blastoise", 946, "Numel", 500, 1_049.0),
        ("Blastoise", 984, "Numel", 500, 1_057.0),
        ("Blastoise", 882, "Numel", 500, 1_006.0),
        ("Charizard", 909, "Nincada", 500, 914.0),
        ("Charizard", 698, "Nincada", 500, 711.0),
    ];

    fn do_cartao(me: &str, level: u32) -> Fighter {
        Fighter::from_card(species(me).unwrap().clone(), f64::from(level), Card::new(2, 1.6, 162.0, false, false))
    }

    #[test]
    fn o_cartao_basta_para_prever_hunts_de_verdade() {
        let erros = MEDIDAS.map(|(me, level, hunt, hunt_level, medido)| {
            let g = Ground { day_type: Some(VENENO), shielded: true, ..ground(hunt, hunt_level) };
            let erro = do_cartao(me, level).kills_per_hour(&g) / medido - 1.0;
            assert!(erro.abs() < 0.10, "{me} Nv {level} em {hunt} Nv {hunt_level}: {:+.0}%", erro * 100.0);
            erro
        });
        assert!(erros.iter().map(|e| e.abs()).sum::<f64>() / 12.0 < 0.04, "{erros:?}");
    }

    #[test]
    fn hp_perdido_bate_com_as_pocoes_gastas() {
        // Forretress gastou perto de 660 mil HP de poção por hora, e Larvitar, 174 mil.
        let hp = |me, level, hunt, hunt_level, kills: f64| {
            let g = Ground { day_type: Some(VENENO), shielded: true, ..ground(hunt, hunt_level) };
            kills * do_cartao(me, level).toll(&g, kills).hp_per_kill
        };
        let forretress = hp("Charizard", 454, "Forretress", 440, 390.0);
        assert!((600e3..760e3).contains(&forretress), "{forretress}");
        let larvitar = hp("Blastoise", 381, "Larvitar", 290, 719.0);
        assert!((130e3..260e3).contains(&larvitar), "{larvitar}");
        assert!(hp("Blastoise", 560, "Larvitar", 290, 967.0) < 80e3);
    }

    #[test]
    fn hunt_que_derruba_o_pokemon_e_reconhecida() {
        let g = ground("Magneton", 80);
        let f = do_cartao("Charizard", 85);
        assert!(f.toll(&g, f.kills_per_hour(&g)).is_deadly());
        let g = ground("Parasect", 50);
        assert!(!f.toll(&g, f.kills_per_hour(&g)).is_deadly());
    }

    #[test]
    fn shiny_e_lendario_sao_mais_fortes() {
        let larvitar = ground("Larvitar", 290);
        let ritmo = |shiny, legendary| {
            Fighter::from_card(species("Gengar").unwrap().clone(), 200.0, Card::new(1, 1.0, 96.0, shiny, legendary)).kills_per_hour(&larvitar)
        };
        assert!(ritmo(false, false) < ritmo(true, false) && ritmo(true, false) < ritmo(false, true));
    }

    #[test]
    fn chega_perto_da_previsao_do_proprio_jogo() {
        // Para o mesmo Pokemon, a Melhor hunt do jogo previu 1058 abates/h em Ancient Pupitar Nv 150 e
        // 761 em Larvitar Nv 290.
        for nome in ["Tyranitar", "Charizard", "Gengar", "Dragonite", "Blastoise", "Machamp"] {
            let f = Fighter::from_measure(species(nome).unwrap().clone(), 350.0, &ground("Ancient Pupitar", 150), 1058.0).unwrap();
            let k = f.kills_per_hour(&ground("Larvitar", 290));
            assert!((0.8..1.1).contains(&(k / 761.0)), "{nome}: {k:.0}");
        }
    }

    #[test]
    fn a_hunt_de_origem_volta_ao_ritmo_medido() {
        let larvitar = ground("Larvitar", 290);
        for medido in [120.0, 506.0, 1_100.0, 2_000.0] {
            let f = Fighter::from_measure(species("Tyranitar").unwrap().clone(), 350.0, &larvitar, medido).unwrap();
            let volta = f.kills_per_hour(&larvitar);
            assert!((volta / medido - 1.0).abs() < 0.02, "{medido} virou {volta}");
        }
    }

    #[test]
    fn selvagem_do_tipo_do_dia_demora_mais() {
        const PEDRA: Type = 12;
        let larvitar = ground("Larvitar", 290);
        let f = Fighter::from_measure(species("Blastoise").unwrap().clone(), 350.0, &larvitar, 400.0).unwrap();
        let no_dia = Ground { day_type: Some(PEDRA), ..ground("Larvitar", 290) };
        assert!(f.kills_per_hour(&no_dia) < 0.6 * 400.0);
        assert!(f.toll(&no_dia, 400.0).worst_hit > 1.9 * f.toll(&larvitar, 400.0).worst_hit);
        // Com o Shield do Novato, o selvagem fica normal, mas o Pokemon da pessoa segue 2x.
        let protegido = Ground { shielded: true, ..no_dia };
        assert!((f.kills_per_hour(&protegido) / 400.0 - 1.0).abs() < 0.02);
        let f = Fighter::from_measure(species("Tyranitar").unwrap().clone(), 350.0, &larvitar, 400.0).unwrap();
        assert!(f.kills_per_hour(&protegido) > 1.3 * 400.0);
    }

    #[test]
    fn golpes_sem_efeito_nao_matam() {
        let normal = unnamed(&[0]).unwrap();
        assert!(Fighter::from_measure(normal, 350.0, &ground("Gengar", 100), 300.0).is_none());
        assert!(unnamed(&[]).is_none());
    }

    #[test]
    fn mais_nivel_nunca_rende_bem_menos() {
        // O caminho entre hunts compara níveis vizinhos: um tropeço da simulação viraria uma troca falsa.
        for (me, hunt, hunt_level) in [("Charizard", "Forretress", 440), ("Charizard", "Spinarak", 230), ("Blastoise", "Larvitar", 290)] {
            let g = ground(hunt, hunt_level);
            let ritmos: Vec<f64> = (0..12).map(|i| do_cartao(me, 300).at_level(300.0 * 1.04_f64.powi(i)).kills_per_hour(&g)).collect();
            assert!(ritmos.windows(2).all(|w| w[1] > 0.97 * w[0]), "{me} em {hunt}: {ritmos:?}");
            assert!(ritmos[11] > 1.2 * ritmos[0]);
        }
    }

    #[test]
    fn z_move_acelera_e_o_do_inicial_menos() {
        let g = ground("Delibird", 440);
        let card = Card::new(2, 1.6, 162.0, false, false);
        let ritmo = |z: Option<bool>| {
            let me = species("Charizard").unwrap().clone();
            let me = match z { Some(starter) => me.with_z_move(ZMove { kind: 1, starter }), None => me };
            Fighter::from_card(me, 250.0, card).kills_per_hour(&g)
        };
        assert!(ritmo(None) < ritmo(Some(true)) && ritmo(Some(true)) < ritmo(Some(false)));
    }

    #[test]
    fn xp_de_cada_nivel_segue_a_tabela_do_jogo() {
        // Do nível 2 para o 3 são 100 de XP; do 8 para o 9, 2.200.
        assert_eq!((total_xp(3.0) - total_xp(2.0)).round(), 100.0);
        assert_eq!((total_xp(9.0) - total_xp(8.0)).round(), 2_200.0);
        assert_eq!(total_xp(1.0), 0.0);
    }
}
