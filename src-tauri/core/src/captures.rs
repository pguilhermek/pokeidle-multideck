//! Capturas que o jogo anota no histórico dele, para o app avisar uma por uma.
//!
//! O jogo grava as últimas 100 capturas no navegador mesmo com os avisos e os sons dele desligados, e com
//! a conta escondida. Por isso o app lê esse histórico, e não o que aparece na tela.
use crate::forecast::{species, Split};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// Capturas comuns da mesma leitura dividem um aviso. Mais linhas que isto seriam cortadas pelo sistema.
const LINES_PER_NOTICE: usize = 3;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Capture {
    /// Quando foi, em milésimos de segundo.
    em: i64,
    id: Option<i64>,
    nome: String,
    level: u32,
    #[serde(default)]
    shiny: bool,
    quality: Option<f64>,
    potencia: Option<u32>,
    ivs: Option<Ivs>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ivs {
    hp: u32,
    atk: u32,
    def: u32,
    sp_atk: u32,
    sp_def: u32,
    speed: u32,
}

impl Ivs {
    fn all(&self) -> [u32; 6] {
        [self.hp, self.atk, self.def, self.sp_atk, self.sp_def, self.speed]
    }
}

#[derive(Debug, PartialEq)]
pub struct CaptureNotice {
    pub title: String,
    pub body: String,
    pub shiny: bool,
}

/// O que já foi avisado em uma conta.
#[derive(Default)]
pub struct CaptureTracker {
    opened_at: i64,
    seen: HashSet<(i64, Option<i64>)>,
}

impl CaptureTracker {
    /// O histórico guarda capturas de outros dias: só valem as feitas depois que a conta abriu no app.
    pub fn new(opened_at_ms: i64) -> Self {
        Self { opened_at: opened_at_ms, ..Default::default() }
    }

    /// Recebe o histórico como o jogo o gravou e devolve só as capturas novas, da mais antiga para a mais nova.
    pub fn on_reading(&mut self, history: &str) -> Vec<Capture> {
        let entries: Vec<serde_json::Value> = serde_json::from_str(history).unwrap_or_default();
        let entries = entries.into_iter().rev().filter_map(|e| serde_json::from_value::<Capture>(e).ok());
        entries.filter(|c| c.em >= self.opened_at && self.seen.insert((c.em, c.id))).collect()
    }
}

/// Os IVs com que um Pokemon foi capturado, se o histórico do jogo ainda tem a captura dele. Não mudam mais.
pub fn split_when_caught(history: &str, id: &str) -> Option<Split> {
    let id = id.parse::<i64>().ok()?;
    let entries: Vec<serde_json::Value> = serde_json::from_str(history).ok()?;
    let caught = entries.into_iter().filter_map(|e| serde_json::from_value::<Capture>(e).ok()).find(|c| c.id == Some(id))?;
    Some(Split { ivs: caught.ivs?.all().map(f64::from), refine: [0.0; 6] })
}

/// Cada shiny tem um aviso só dele. As outras capturas da mesma leitura vão juntas, sem faltar nenhuma.
pub fn notices(account: &str, captures: &[Capture]) -> Vec<CaptureNotice> {
    let (shinies, common): (Vec<_>, Vec<_>) = captures.iter().partition(|c| c.shiny);
    let shinies = shinies.into_iter().map(|c| CaptureNotice {
        title: format!("✨ SHINY! {account} capturou {}", c.nome),
        body: format!("Nv {} · {}", c.level, c.seals()),
        shiny: true,
    });
    let common = common.chunks(LINES_PER_NOTICE).map(|group| match group {
        [c] => CaptureNotice {
            title: format!("{account} capturou {}", c.nome),
            body: format!("Nv {} · {}\nNão é shiny", c.level, c.seals()),
            shiny: false,
        },
        _ => CaptureNotice {
            title: format!("{account}: {} capturas, nenhuma shiny", group.len()),
            body: group.iter().map(|c| format!("{} Nv {} · {}", c.nome, c.level, c.seals())).collect::<Vec<_>>().join("\n"),
            shiny: false,
        },
    });
    shinies.chain(common).collect()
}

impl Capture {
    /// Os mesmos selos do cartão do jogo. O que o jogo não informou fica de fora.
    fn seals(&self) -> String {
        let decimals = |n: f64| format!("{n:.3}").replace('.', ",");
        let nota = if is_legendary(&self.nome) { Some("GLITCH".into()) } else { self.nota().map(|n| format!("N {}", decimals(n))) };
        [
            self.potencia.map(|p| format!("P{p}")),
            self.ivs.map(|ivs| format!("IV {}", ivs.all().iter().sum::<u32>())),
            self.quality.map(|q| format!("Q {}", decimals(q))),
            nota,
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
    }

    /// O jogo não guarda a Nota no histórico: ela é calculada na hora, com a fórmula do arquivo público
    /// `nota-pokemon.mjs`. Um Pokemon evoluído nunca vale menos que o anterior mais 0,1 por evolução.
    fn nota(&self) -> Option<f64> {
        let (quality, potency, ivs) = (self.quality?, self.potencia?, self.ivs?.all().map(f64::from));
        nota_of(&self.nome, ivs, quality, potency, self.shiny)
    }
}

fn nota_of(shown_name: &str, ivs: [f64; 6], quality: f64, potency: u32, shiny: bool) -> Option<f64> {
    let of = |name: &str| Some(nota(species(name)?.base_stats(), ivs, quality, potency, shiny));
    let own = of(shown_name)?;
    let name = shown_name.trim_start_matches(|c: char| !c.is_alphanumeric()).trim_start_matches("Shiny ");
    let earlier = std::iter::successors(earlier_form(name), |n| earlier_form(n)).zip(1..);
    let floors = earlier.filter_map(|(form, steps)| Some((of(form)? + f64::from(steps) * 0.1).min(10.0)));
    let best = floors.fold(own, f64::max);
    Some(thousandths(best))
}

/// A Nota de um Pokemon de que só se sabe a soma dos IVs: ela é repartida por igual, como o jogo faz.
pub(crate) fn nota_from_total_iv(name: &str, total_iv: f64, quality: f64, potency: u32, shiny: bool) -> Option<f64> {
    let total = total_iv as u32;
    let ivs = std::array::from_fn(|i| f64::from(total / 6 + u32::from((i as u32) < total % 6)));
    nota_of(name, ivs, quality, potency, shiny)
}

/// De qual espécie cada uma evolui, uma por linha: evoluído;anterior. Vem dos dados públicos da PokeAPI.
const EVOLUTIONS: &str = include_str!("evolutions.txt");

fn earlier_form(name: &str) -> Option<&'static str> {
    static ALL: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    ALL.get_or_init(|| EVOLUTIONS.lines().filter_map(|l| l.split_once(';')).collect()).get(name).copied()
}

/// Lendários e míticos, que no jogo mostram "GLITCH" no lugar da Nota. As formas deles contêm o nome.
const LEGENDARIES: &[&str] = &[
    "Articuno", "Zapdos", "Moltres", "Mewtwo", "Mew", "Raikou", "Entei", "Suicune", "Lugia", "Ho-oh", "Celebi",
    "Regirock", "Regice", "Registeel", "Latias", "Latios", "Kyogre", "Groudon", "Rayquaza", "Jirachi", "Deoxys",
    "Uxie", "Mesprit", "Azelf", "Dialga", "Palkia", "Heatran", "Regigigas", "Giratina", "Cresselia", "Phione",
    "Manaphy", "Darkrai", "Shaymin", "Arceus", "Victini", "Cobalion", "Terrakion", "Virizion", "Tornadus",
    "Thundurus", "Reshiram", "Zekrom", "Landorus", "Kyurem", "Keldeo", "Meloetta", "Genesect", "Xerneas",
    "Yveltal", "Zygarde", "Diancie", "Hoopa", "Volcanion", "Type: Null", "Silvally", "Tapu Koko", "Tapu Lele",
    "Tapu Bulu", "Tapu Fini", "Cosmog", "Cosmoem", "Solgaleo", "Lunala", "Nihilego", "Buzzwole", "Pheromosa",
    "Xurkitree", "Celesteela", "Kartana", "Guzzlord", "Necrozma", "Magearna", "Marshadow", "Poipole", "Naganadel",
    "Stakataka", "Blacephalon", "Zeraora", "Meltan", "Melmetal", "Zacian", "Zamazenta", "Eternatus", "Kubfu",
    "Urshifu", "Zarude", "Regieleki", "Regidrago", "Glastrier", "Spectrier", "Calyrex", "Enamorus", "Wo-Chien",
    "Chien-Pao", "Ting-Lu", "Chi-Yu", "Koraidon", "Miraidon", "Walking Wake", "Iron Leaves", "Okidogi",
    "Munkidori", "Fezandipiti", "Ogerpon", "Gouging Fire", "Raging Bolt", "Iron Boulder", "Iron Crown",
    "Terapagos", "Pecharunt",
];

fn is_legendary(name: &str) -> bool {
    let name = format!(" {} ", name.to_lowercase());
    LEGENDARIES.iter().any(|legend| name.contains(&format!(" {} ", legend.to_lowercase())))
}

fn thousandths(n: f64) -> f64 {
    (n * 1000.0).round() / 1000.0
}

/// Soma dos atributos de nascença. Ordem: hp, atk, def, spAtk, spDef, speed.
fn birth_stats(bases: [f64; 6], ivs: [f64; 6], quality: f64, potency: u32, shiny: bool) -> f64 {
    const QUALITY_POWER: [f64; 6] = [0.95, 0.8, 0.8, 0.8, 0.8, 0.95];
    let potency = crate::forecast::POTENCY[potency.clamp(1, 5) as usize - 1];
    let born = potency * if shiny { 3.0 } else { 1.0 };
    (0..6).map(|i| ((bases[i] + 2.0 * ivs[i]) * quality.clamp(0.8, 1.8).powf(QUALITY_POWER[i]) * born).round()).sum()
}

/// Posição, de 0 a 1, entre o pior e o melhor nascimento possível com estes atributos de base.
fn strength(stats: f64) -> f64 {
    let (min, max) = extremes([80.0; 6]);
    let raw = 10.0 * (stats.clamp(min, max).ln() - min.ln()) / (max.ln() - min.ln());
    thousandths(raw) / 10.0
}

fn extremes(bases: [f64; 6]) -> (f64, f64) {
    (birth_stats(bases, [1.0; 6], 0.8, 1, false), birth_stats(bases, [32.0; 6], 1.8, 5, true))
}

fn nota(bases: [f64; 6], ivs: [f64; 6], quality: f64, potency: u32, shiny: bool) -> f64 {
    let (min, max) = extremes(bases);
    let (min, max) = (strength(min), strength(max));
    let own = strength(birth_stats(bases, ivs, quality, potency, shiny)).clamp(min, max);
    thousandths(10.0 * (own - min) / (max - min))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(em: i64, nome: &str, extra: &str) -> String {
        format!(
            r#"{{"em":{em},"id":{em},"nome":"{nome}","level":290,"shiny":false,"speciesId":6,"quality":1.6,"potencia":2,
               "ivs":{{"hp":27,"atk":27,"def":27,"spAtk":27,"spDef":27,"speed":27}},"lookShiny":null{extra}}}"#
        )
    }

    fn read(t: &mut CaptureTracker, entries: &[String]) -> Vec<CaptureNotice> {
        notices("Conta 1", &t.on_reading(&format!("[{}]", entries.join(","))))
    }

    #[test]
    fn avisa_cada_captura_uma_vez() {
        let mut t = CaptureTracker::new(1_000);
        let (antiga, a, b) = (entry(999, "Pidgey", ""), entry(2_000, "Charizard", ""), entry(3_000, "Larvitar", ""));
        assert!(read(&mut t, &[antiga.clone()]).is_empty());
        let avisos = read(&mut t, &[a.clone(), antiga.clone()]);
        // N 3,704 é o que o jogo mostrou em um Charizard de verdade com estes mesmos números.
        assert_eq!(avisos, [CaptureNotice {
            title: "Conta 1 capturou Charizard".into(),
            body: "Nv 290 · P2 · IV 162 · Q 1,600 · N 3,704\nNão é shiny".into(),
            shiny: false,
        }]);
        assert!(read(&mut t, &[a.clone(), antiga.clone()]).is_empty());
        assert_eq!(read(&mut t, &[b.clone(), a, antiga]).len(), 1);
        // Limpar o histórico no jogo não repete nem perde nada.
        assert!(read(&mut t, &[]).is_empty());
        assert_eq!(read(&mut t, &[entry(4_000, "Pidgey", "")]).len(), 1);
        // Sem login ou com um formato desconhecido, não há aviso.
        assert!(t.on_reading("").is_empty() && t.on_reading("{}").is_empty() && t.on_reading("[null,{}]").is_empty());
    }

    #[test]
    fn muitas_de_uma_vez_viram_poucos_avisos_sem_faltar_nenhuma() {
        let mut t = CaptureTracker::new(0);
        let mut entries: Vec<String> = (1..=7).rev().map(|n| entry(n, &format!("Comum{n}"), "")).collect();
        entries.insert(3, entry(50, "Shiny Larvitar", r#","shiny":true"#).replace(r#""shiny":false,"#, ""));
        let avisos = read(&mut t, &entries);
        assert_eq!(avisos.iter().map(|a| a.shiny).collect::<Vec<_>>(), [true, false, false, false]);
        assert!(avisos[0].title.starts_with("✨ SHINY! Conta 1 capturou Shiny Larvitar"));
        let tudo: String = avisos.iter().map(|a| format!("{}\n{}\n", a.title, a.body)).collect();
        assert!((1..=7).all(|n| tudo.contains(&format!("Comum{n}"))), "{tudo}");
        assert_eq!(avisos[1].body.lines().count(), 3);
    }

    #[test]
    fn nota_igual_a_do_jogo() {
        let ivs = |soma: u32| std::array::from_fn(|i| f64::from(soma / 6 + u32::from((i as u32) < soma % 6)));
        let de = |nome: &str, soma| nota(species(nome).unwrap().base_stats(), ivs(soma), 1.594, 1, false);
        // Valores vistos no jogo: 3,446 e 2,823 (este pelo piso da evolução). O app sabe só a soma dos IVs.
        assert!((de("Ninjask", 158) - 3.446).abs() < 0.01);
        assert!((de("Nincada", 158) + 0.1 - 2.823).abs() < 0.01);
        let shedinja = entry(1, "Shedinja", "").replace("1.6", "1.594").replace(r#""potencia":2"#, r#""potencia":1"#);
        let c: Capture = serde_json::from_str(&shedinja).unwrap();
        assert!((c.nota().unwrap() - thousandths(nota(species("Nincada").unwrap().base_stats(), ivs(162), 1.594, 1, false) + 0.1)).abs() < 1e-9);
        assert!(EVOLUTIONS.lines().all(|l| l.split(';').all(|name| species(name).is_some())));
    }

    #[test]
    fn lendario_e_especie_desconhecida() {
        let selos = |nome: &str| serde_json::from_str::<Capture>(&entry(1, nome, "")).unwrap().seals();
        assert!(selos("Mewtwo").ends_with("Q 1,600 · GLITCH"));
        assert!(selos("Dialga Origin").ends_with("GLITCH"));
        assert_eq!(selos("Novidade"), "P2 · IV 162 · Q 1,600");
    }
}
