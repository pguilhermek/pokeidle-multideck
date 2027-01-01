use crate::forecast::{type_from_label, Card, Split, Type, ZMove};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize)]
pub struct SlotTelemetry {
    pub slot_id: u8,
    pub status: String,      // "ok" | "warn" | "err"
    pub status_text: String,
    pub trainer: String,
    pub level: String,
    pub hunt: String,
    /// O quadro "XP TREINADOR" estava na tela nesta leitura.
    pub xp_visible: bool,
    pub xp_total: u64,
    pub xp_per_hour: u64,
    pub coins_per_hour: u64,
    pub kills_per_hour: u64,
    pub captures_per_hour: u64,
    pub pokeballs: Option<u32>,
    pub potions: Option<u32>,
    pub revives: Option<u32>,
    pub is_conflict: bool,
    pub is_reconnecting: bool,
    pub is_blank: bool,
    pub is_login: bool,
    /// Totais da sessão do jogo, de onde sai o rendimento de cada hunt.
    pub meter: Option<MeterReading>,
    /// Tipagem do dia, que o ícone da cena e o Modo Economia mostram.
    pub day_type: Option<Type>,
    /// Se o Shield do Novato protege a conta; o jogo só mostra junto do ícone da tipagem.
    pub shielded: Option<bool>,
    pub place: Place,
    /// Pokemon em campo.
    pub active: ActivePokemon,
    pub xp_bonus: Option<XpBonus>,
    /// Quanto do nível atual o treinador já fez, de 0 a 1.
    pub trainer_progress: Option<f64>,
    /// HP do Pokemon em campo: agora e cheio.
    pub hp: Option<(u64, u64)>,
    /// XP que o nível atual do Pokemon pede, do começo ao fim.
    pub level_xp: Option<u64>,
}

/// O que o app lê de uma página do jogo: o texto, e peças que o jogo mantém prontas mesmo quando estão
/// fora da tela. É só leitura, feita pelo `PAGE_TEXT_SCRIPT`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Page {
    pub title: String,
    pub body: String,
    /// Lista de hunts do Mapa, quando está aberta.
    pub map: String,
    pub trainer: String,
    pub trainer_level: String,
    /// "45,12%".
    pub trainer_xp: String,
    /// "Larvitar · nível 290" ou "Centro Pokemon · Cerulean".
    pub place: String,
    pub card: Option<PageCard>,
    /// Ficha de um Pokemon, quando a pessoa abriu.
    pub sheet: Option<PageSheet>,
    /// "XP+348,3%", ou com um segundo bônus, que é o do Pokemon.
    pub bonus: String,
    pub day: Option<PageDay>,
}

/// Ficha de um Pokemon. Só ela mostra o IV e o refino de cada atributo.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PageSheet {
    /// "#1234567".
    pub id: String,
    /// "IV 26", na ordem de `PerStat`.
    pub ivs: Vec<String>,
    /// Atributo e refino dele, como ("spAtk", "+3"). Sem refino, "·".
    pub refine: Vec<(String, String)>,
}

impl PageSheet {
    pub fn read(&self) -> Option<(String, Split)> {
        let digits = |text: &str| text.chars().filter(char::is_ascii_digit).collect::<String>();
        let ivs: Vec<f64> = self.ivs.iter().filter_map(|iv| digits(iv).parse().ok()).filter(|iv| (1.0..=32.0).contains(iv)).collect();
        let mut refine = [0.0; 6];
        for (stat, points) in &self.refine {
            let which = ["hp", "atk", "def", "spAtk", "spDef"].iter().position(|s| s == stat)?;
            refine[which] = digits(points).parse().unwrap_or(0.0);
        }
        let id = Some(digits(&self.id)).filter(|id| !id.is_empty())?;
        Some((id, Split { ivs: ivs.try_into().ok()?, refine }))
    }
}

/// Cartão do Pokemon em campo.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PageCard {
    /// Número do Pokemon no jogo.
    pub id: String,
    pub name: String,
    /// Primeira linha da dica do cartão: a espécie, quando o Pokemon tem apelido.
    pub hint: String,
    pub level: String,
    pub types: Vec<String>,
    /// "P2IV 162Q 1,600N 3,704".
    pub badges: String,
    /// "123 / 456 xp".
    pub xp: String,
    /// Tipo do Z-Move, como "FIRE".
    pub z_move: String,
    /// O Z-Move é o do inicial, mais fraco.
    pub starter_z: bool,
    /// Tem o golpe ensinado que acerta vários de uma vez.
    pub area_move: bool,
    /// "1.200 / 4.800".
    pub hp: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PageDay {
    pub kind: String,
    pub shield: bool,
}

/// Bônus de XP em %, que vale para o treinador e para o Pokemon separadamente.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct XpBonus {
    pub trainer: f64,
    pub pokemon: f64,
}

/// Totais que só aumentam, para medir uma hunt pelo quanto eles andam.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MeterReading {
    /// Bônus de XP do treinador, em %.
    pub xp_bonus: f64,
    pub xp: u64,
    /// Só o quadro da sessão mostra.
    pub coins: Option<i64>,
    pub kills: u64,
}

/// O que o cartão do Pokemon em campo mostra; vazio quando não deu para ler.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ActivePokemon {
    /// Número do Pokemon no jogo.
    pub id: String,
    pub name: String,
    /// Espécie, quando o nome é um apelido.
    pub species: String,
    pub level: u32,
    /// Quanto do nível atual já foi feito, de 0 a 1.
    pub progress: f64,
    pub types: Vec<Type>,
    pub card: Option<Card>,
    pub z_move: Option<ZMove>,
    /// Tem o golpe que acerta vários de uma vez, que o cálculo não conta.
    pub area_move: bool,
    pub seals: Option<Seals>,
    /// O "+5" ao lado do nome.
    pub refine: u32,
    /// A marca "▼" ao lado do nome.
    pub demoralized: bool,
}

/// Os selos do cartão como o jogo os mostra. O cálculo usa o que sai deles, em `Card`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Seals {
    pub potency: usize,
    pub total_iv: f64,
    pub quality: f64,
    /// A nota "N", que os lendários não têm.
    pub score: Option<f64>,
    pub shiny: bool,
    pub legendary: bool,
}

impl Seals {
    fn card(&self) -> Card {
        Card::new(self.potency, self.quality, self.total_iv, self.shiny, self.legendary)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub enum Place {
    Hunt { name: String, level: u32 },
    /// Centro Pokemon, para onde a equipe volta quando cai.
    Center,
    /// Boss, Safari, Torre, casa: rendem na sessão, mas não são hunt.
    #[default]
    Other,
}

/// Uma área do Mapa do jogo.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub name: String,
    pub level: u32,
    /// Outros Pokemon que aparecem nela.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<String>,
}

/// Áreas do Mapa aberto em modo Lista. Cada linha traz o nome, às vezes "também: ...", e "Nv 290".
/// O cabeçalho da lista precisa estar no começo do texto: outras telas também mostram nome e nível.
pub fn read_hunt_list(text: &str) -> Vec<Area> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if !["pokemon", "nível", "tipo"].iter().all(|title| lines.next().is_some_and(|l| l.to_lowercase() == *title)) {
        return Vec::new();
    }
    let lines: Vec<&str> = lines.collect();
    let mut areas = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(level) = line.strip_prefix("Nv ").and_then(|n| n.replace('.', "").parse().ok()) else { continue };
        let above = |n: usize| i.checked_sub(n).map(|i| lines[i]);
        let others = above(1).and_then(|l| l.strip_prefix("também: "));
        let name = if others.is_some() { above(2) } else { above(1) };
        if let Some(name) = name.filter(|n| n.chars().count() <= 40) {
            let others = others.map(|o| o.split(", ").map(String::from).collect()).unwrap_or_default();
            areas.push(Area { name: name.to_string(), level, others });
        }
    }
    areas
}

/// "Tipagem do dia", o tempo que falta, o nome do dia e o tipo, um embaixo do outro.
fn find_day_type(text: &str) -> Option<Type> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines.find(|l| l.to_lowercase() == "tipagem do dia")?;
    lines.take(4).find_map(type_from_label)
}

fn parse_pt_number(raw: &str) -> u64 {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
        .collect();
    if cleaned.is_empty() {
        return 0;
    }
    // Brazilian format uses '.' for thousands and ',' for decimals (e.g. 69.873.525 or 0,0)
    let int_part = cleaned.split(',').next().unwrap_or(&cleaned);
    let digits: String = int_part.chars().filter(|c| c.is_ascii_digit()).collect();
    digits.parse::<u64>().unwrap_or(0)
}

#[derive(Clone, Copy, PartialEq)]
enum Banner {
    Conflict,
    Reconnecting,
}

/// "-69.253" e "−69.253" viram -69253.
fn parse_pt_signed(raw: &str) -> i64 {
    let value = parse_pt_number(raw) as i64;
    if raw.starts_with(['-', '−']) { -value } else { value }
}

/// Primeira linha "Larvitar · nível 290" ou "Dragonite · Outland 2 · nível 290". Só aceita os
/// caracteres de nomes de Pokemon, porque o texto da página inclui o que outros escrevem no chat.
fn find_hunt(text: &str) -> Option<(String, u32)> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?im)^[ \t]*(?:MODO ECONOMIA[ \t]+)?([A-Za-zÀ-ÿ0-9\-'’.:♀♂ ]{2,28}(?:·[A-Za-zÀ-ÿ0-9 ]{2,20})?)[ \t]*[·•][ \t]*n[ií]vel[ \t]*(\d+)[ \t]*$").unwrap()
    });
    let cap = re.captures(text)?;
    Some((cap[1].trim().to_string(), cap[2].parse().ok()?))
}

/// O cartão do Pokemon em campo é o único que mostra "poder". Antes dele vêm o nome, o nível e os tipos;
/// depois, os selos "P2 IV 162 Q 1,600 N 3,704".
fn find_active_pokemon(text: &str) -> ActivePokemon {
    static RE_POWER: OnceLock<Regex> = OnceLock::new();
    static RE_NAME: OnceLock<Regex> = OnceLock::new();
    let re_power = RE_POWER.get_or_init(|| Regex::new(r"(?m)\bpoder [\d.]+[ \t]*$").unwrap());
    // Entre o nome e o nível podem vir o refino ("+5") e a marca de desmoralizado ("▼").
    let re_name = RE_NAME.get_or_init(|| Regex::new(r"(?m)^(\S[^\n]*?)(?:\s*\+([\d.]+))?\s*(▼?)\s+Nv[ \t]*(\d+)").unwrap());
    let Some(power) = re_power.find(text) else {
        return Default::default();
    };
    let Some(name) = re_name.captures_iter(&text[..power.start()]).last() else {
        return Default::default();
    };
    let types = text[name.get(0).unwrap().end()..power.start()].split_whitespace().filter_map(type_from_label);
    let seals = read_badges(&text[power.end()..], name[1].starts_with('✨'));
    let (refine, demoralized) = (name.get(2).map_or(0, |n| parse_pt_number(n.as_str()) as u32), !name[3].is_empty());
    ActivePokemon {
        name: name[1].to_string(),
        level: name[4].parse().unwrap_or(0),
        types: types.collect(),
        card: seals.as_ref().map(|s| s.card().with_marks(refine, demoralized)),
        seals,
        refine,
        demoralized,
        ..Default::default()
    }
}

/// Selos do cartão: "P2 IV 162 Q 1,600 N 3,704", juntos ou um por linha.
fn read_badges(text: &str, shiny: bool) -> Option<Seals> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"^\s*P\s*([1-5])\s*IV\s*(\d{1,3})\s*Q\s*(\d{1,2}[.,]\d{1,3})(?:\s*(?:(GLITCH)|N\s*(\d+[.,]\d{1,3})))?").unwrap()
    });
    let c = re.captures(text)?;
    let decimal = |n: &str| n.replace(',', ".").parse::<f64>().ok();
    // No lugar da nota, os lendários mostram "GLITCH".
    Some(Seals {
        potency: c[1].parse().ok()?,
        total_iv: c[2].parse().ok()?,
        quality: decimal(&c[3]).filter(|q| *q > 0.0)?,
        score: c.get(5).and_then(|n| decimal(n.as_str())),
        shiny,
        legendary: c.get(4).is_some(),
    })
}

fn read_card(card: &PageCard) -> Option<ActivePokemon> {
    static RE_NAME: OnceLock<Regex> = OnceLock::new();
    let re_name = RE_NAME.get_or_init(|| Regex::new(r"^(.*?)(?:\s*\+([\d.]+))?\s*(▼?)$").unwrap());
    let level = parse_pt_number(&card.level) as u32;
    let parts = re_name.captures(card.name.trim())?;
    let name = Some(parts[1].to_string()).filter(|n| !n.is_empty() && level > 0)?;
    let seals = read_badges(&card.badges, name.starts_with('✨'));
    let (refine, demoralized) = (parts.get(2).map_or(0, |n| parse_pt_number(n.as_str()) as u32), !parts[3].is_empty());
    let progress = card.xp.split_once('/').map_or(0.0, |(done, whole)| {
        (parse_pt_number(done) as f64 / parse_pt_number(whole).max(1) as f64).clamp(0.0, 1.0)
    });
    Some(ActivePokemon {
        id: card.id.trim().to_string(),
        card: seals.as_ref().map(|s| s.card().with_marks(refine, demoralized)),
        seals,
        refine,
        demoralized,
        species: card.hint.trim().to_string(),
        name,
        level,
        progress,
        types: card.types.iter().filter_map(|t| type_from_label(t)).collect(),
        z_move: type_from_label(&card.z_move).map(|kind| ZMove { kind, starter: card.starter_z }),
        area_move: card.area_move,
    })
}

fn read_place(text: &str) -> Place {
    if text.lines().any(|l| l.trim().starts_with("Centro Pokemon ·")) {
        return Place::Center;
    }
    find_hunt(text).map_or(Place::Other, |(name, level)| Place::Hunt { name, level })
}

fn read_bonus(text: &str) -> Option<XpBonus> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\+([\d.]+(?:,\d+)?)\s*%").unwrap());
    let mut all = re.captures_iter(text).filter_map(|c| c[1].replace('.', "").replace(',', ".").parse::<f64>().ok());
    let trainer = all.next()?;
    Some(XpBonus { trainer, pokemon: all.next().unwrap_or(trainer) })
}

/// Lê a página inteira. As peças prontas valem mais que o texto, que só mostra o que está na tela.
pub fn parse_page(slot_id: u8, page: &Page) -> SlotTelemetry {
    let mut t = parse_hud_snapshot(slot_id, &page.title, &page.body);
    if t.is_blank || t.is_login || t.is_conflict || t.is_reconnecting {
        return t;
    }
    let trainer = page.trainer.trim();
    let trainer_level = parse_pt_number(&page.trainer_level);
    if !trainer.is_empty() && trainer_level > 0 {
        (t.trainer, t.level) = (trainer.to_string(), trainer_level.to_string());
    }
    if !page.place.trim().is_empty() {
        t.place = read_place(&page.place);
    }
    if let Some(active) = page.card.as_ref().and_then(read_card) {
        t.active = active;
    }
    if let Some(card) = &page.card {
        let bar = |text: &str| text.split_once('/').map(|(now, whole)| (parse_pt_number(now), parse_pt_number(whole))).filter(|b| b.1 > 0);
        t.hp = bar(&card.hp);
        t.level_xp = bar(&card.xp).map(|b| b.1);
    }
    t.xp_bonus = read_bonus(&page.bonus).or(t.xp_bonus);
    t.trainer_progress = page.trainer_xp.trim().trim_end_matches('%').replace(',', ".").parse().ok().map(|p: f64| (p / 100.0).clamp(0.0, 1.0));
    if let Some(day) = &page.day {
        t.day_type = type_from_label(&day.kind).or(t.day_type);
        t.shielded = Some(day.shield);
    }
    t
}

fn read_meter(text: &str) -> Option<MeterReading> {
    static RE_BONUS: OnceLock<Regex> = OnceLock::new();
    static RE_XP: OnceLock<Regex> = OnceLock::new();
    static RE_COINS: OnceLock<Regex> = OnceLock::new();
    static RE_KILLS: OnceLock<Regex> = OnceLock::new();
    let first = |cell: &'static OnceLock<Regex>, pattern: &str| {
        let re = cell.get_or_init(|| Regex::new(pattern).unwrap());
        re.captures(text).map(|c| c[1].to_string())
    };

    // Com bônus diferentes para treinador e Pokemon, o do treinador vem primeiro.
    let bonus = first(&RE_BONUS, r"(?i)\bXP\s+\+([\d.]+(?:,\d+)?)\s*%")?;
    let xp = first(&RE_XP, r"(?i)XP\s+TREINADOR\s+([\d.]+)\s+[\d.]+\s*/h")?;
    let coins = first(&RE_COINS, r"(?i)LUCRO\s+L[IÍ]QUIDO\s+([-−]?[\d.]+)\s+[-−]?[\d.]+\s*/h")?;
    // "ABATES" no Modo Economia e "Pokemon abatidos" no painel Sessão.
    let kills = first(&RE_KILLS, r"(?i)ABAT(?:ES|IDOS)\s+([\d.]+)\s+[\d.]+\s*/h")?;

    Some(MeterReading {
        xp_bonus: bonus.replace('.', "").replace(',', ".").parse().ok()?,
        xp: parse_pt_number(&xp),
        coins: Some(parse_pt_signed(&coins)),
        kills: parse_pt_number(&kills),
    })
}

/// Procura os avisos do próprio jogo linha a linha. O texto da página inclui o chat,
/// então uma frase solta no meio de uma mensagem não pode contar como aviso.
fn find_banner(lower: &str) -> Option<Banner> {
    let mut reconnecting = false;
    let mut prev = "";
    for line in lower.lines().map(str::trim).filter(|l| !l.is_empty()) {
        // Mensagem de chat: "09:33 nick [123]: texto", ou o texto logo abaixo de "nick [123]:"
        let is_chat = line.contains("]:") || line.contains(": ") || prev.ends_with(':');
        prev = line;
        if is_chat {
            continue;
        }
        if line == "conta aberta em outro lugar"
            || line.starts_with("esta conta foi aberta em outro aparelho")
        {
            return Some(Banner::Conflict);
        }
        if line == "sem conexão"
            || line == "desconectado"
            || (line.ends_with("reconectando...") && line.chars().count() <= 60)
        {
            reconnecting = true;
        }
    }
    reconnecting.then_some(Banner::Reconnecting)
}

pub fn parse_hud_snapshot(slot_id: u8, title: &str, body: &str) -> SlotTelemetry {
    let trimmed = body.trim();
    let lower = trimmed.to_lowercase();

    let mut t = SlotTelemetry {
        slot_id,
        status: "ok".to_string(),
        status_text: "Online".to_string(),
        trainer: String::new(),
        level: String::new(),
        hunt: String::new(),
        xp_visible: false,
        xp_total: 0,
        xp_per_hour: 0,
        coins_per_hour: 0,
        kills_per_hour: 0,
        captures_per_hour: 0,
        pokeballs: None,
        potions: None,
        revives: None,
        is_conflict: false,
        is_reconnecting: false,
        is_blank: false,
        is_login: false,
        meter: None,
        day_type: None,
        shielded: None,
        place: Place::Other,
        active: ActivePokemon::default(),
        xp_bonus: None,
        trainer_progress: None,
        hp: None,
        level_xp: None,
    };

    if trimmed.len() < 20 {
        t.status = "warn".to_string();
        t.status_text = "Tela vazia / carregando".to_string();
        t.is_blank = true;
        return t;
    }

    let banner = find_banner(&lower);
    if banner == Some(Banner::Conflict) {
        t.is_conflict = true;
        t.status = "err".to_string();
        t.status_text = "Aberta em outro lugar".to_string();
    } else if banner == Some(Banner::Reconnecting) {
        t.is_reconnecting = true;
        t.status = "warn".to_string();
        t.status_text = "Reconectando...".to_string();
    } else if (lower.contains("entrar") || lower.contains("fazer login"))
        && lower.contains("senha")
        && !lower.contains("automações")
        && !lower.contains("equipe")
    {
        t.is_login = true;
        t.status = "warn".to_string();
        t.status_text = "Aguardando login".to_string();
    }

    // Trainer level (e.g. "Nv 407")
    static RE_LEVEL: OnceLock<Regex> = OnceLock::new();
    let re_level = RE_LEVEL.get_or_init(|| Regex::new(r"(?m)^Nv\s+(\d+)").unwrap());
    if let Some(cap) = re_level.captures(trimmed) {
        t.level = cap[1].to_string();
        // Trainer name is usually the line right above "Nv <num>"
        let lines: Vec<&str> = trimmed.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
        for (i, line) in lines.iter().enumerate() {
            if line.starts_with(&format!("Nv {}", t.level)) && i > 0 {
                let candidate = lines[i - 1];
                if candidate.len() >= 2
                    && candidate.len() <= 24
                    && !candidate.contains(' ')
                    && !candidate.eq_ignore_ascii_case("pokedex")
                {
                    t.trainer = candidate.to_string();
                    break;
                }
            }
        }
    }

    // Hunt name (e.g. "MODO ECONOMIA\nLarvitar · nível 290" or "Larvitar · nível 290")
    if let Some((name, _)) = find_hunt(trimmed) {
        t.hunt = name;
    } else if title.contains('·') {
        if let Some(part) = title.split('·').nth(1) {
            t.hunt = part.trim().to_string();
        }
    }

    // XP TREINADOR: total and /h
    static RE_XP_BLOCK: OnceLock<Regex> = OnceLock::new();
    let re_xp = RE_XP_BLOCK.get_or_init(|| {
        Regex::new(r"(?is)XP\s+TREINADOR\s*([\d\.,]+)\s*([\d\.,]+)\s*/h").unwrap()
    });
    if let Some(cap) = re_xp.captures(trimmed) {
        t.xp_visible = true;
        t.xp_total = parse_pt_number(&cap[1]);
        t.xp_per_hour = parse_pt_number(&cap[2]);
    }

    // LUCRO LÍQUIDO: /h
    static RE_COINS: OnceLock<Regex> = OnceLock::new();
    let re_coins = RE_COINS.get_or_init(|| {
        Regex::new(r"(?is)LUCRO\s+L[IÍ]QUIDO\s*[\d\.,]+\s*([\d\.,]+)\s*/h").unwrap()
    });
    if let Some(cap) = re_coins.captures(trimmed) {
        t.coins_per_hour = parse_pt_number(&cap[1]);
    }

    // ABATES: /h
    static RE_KILLS: OnceLock<Regex> = OnceLock::new();
    let re_kills = RE_KILLS.get_or_init(|| {
        Regex::new(r"(?is)ABATES\s*[\d\.,]+\s*([\d\.,]+)\s*/h").unwrap()
    });
    if let Some(cap) = re_kills.captures(trimmed) {
        t.kills_per_hour = parse_pt_number(&cap[1]);
    }

    // CAPTURAS: /h
    static RE_CAPS: OnceLock<Regex> = OnceLock::new();
    let re_caps = RE_CAPS.get_or_init(|| {
        Regex::new(r"(?is)CAPTURAS\s*[\d\.,]+\s*([\d\.,]+)\s*/h").unwrap()
    });
    if let Some(cap) = re_caps.captures(trimmed) {
        t.captures_per_hour = parse_pt_number(&cap[1]);
    }

    // Supplies in right panel: "<N>\nPokebolas", "<N>\nPoções", "<N>\nRevives"
    static RE_BALLS: OnceLock<Regex> = OnceLock::new();
    let re_balls = RE_BALLS.get_or_init(|| Regex::new(r"(?i)(\d+)\s+Pokebolas?").unwrap());
    if let Some(cap) = re_balls.captures(trimmed) {
        t.pokeballs = cap[1].parse().ok();
    }

    static RE_POTS: OnceLock<Regex> = OnceLock::new();
    let re_pots = RE_POTS.get_or_init(|| Regex::new(r"(?i)(\d+)\s+Po[çc][õo]es").unwrap());
    if let Some(cap) = re_pots.captures(trimmed) {
        t.potions = cap[1].parse().ok();
    }

    static RE_REVS: OnceLock<Regex> = OnceLock::new();
    let re_revs = RE_REVS.get_or_init(|| Regex::new(r"(?i)(\d+)\s+Revives?").unwrap());
    if let Some(cap) = re_revs.captures(trimmed) {
        t.revives = cap[1].parse().ok();
    }

    if !t.is_conflict && !t.is_reconnecting && !t.is_login && !t.is_blank {
        t.meter = read_meter(trimmed);
        t.place = read_place(trimmed);
        t.active = find_active_pokemon(trimmed);
        t.xp_bonus = t.meter.as_ref().map(|m| XpBonus { trainer: m.xp_bonus, pokemon: m.xp_bonus });
        t.day_type = find_day_type(trimmed);
        if !t.hunt.is_empty() {
            t.status_text = format!("Em {}", t.hunt);
        } else {
            t.status_text = "Rodando".to_string();
        }
    }

    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_economy_mode_and_conflict() {
        let sample = r#"
_kenai
Nv 407
MODO ECONOMIA
Larvitar · nível 290
SESSÃO XP +348,3%
7:56 reconectando...
XP TREINADOR
9.243.588
69.873.525/h
LUCRO LÍQUIDO
69.253
523.493/h
ABATES
67
506/h
CAPTURAS
0
0,0/h
CONTA ABERTA EM OUTRO LUGAR
48
Pokebolas
2
Poções
44
Revives
"#;
        let t = parse_hud_snapshot(1, "Poke Idle", sample);
        assert!(t.is_conflict);
        assert_eq!(t.trainer, "_kenai");
        assert_eq!(t.level, "407");
        assert_eq!(t.hunt, "Larvitar");
        assert_eq!(t.xp_total, 9_243_588);
        assert_eq!(t.xp_per_hour, 69_873_525);
        assert_eq!(t.coins_per_hour, 523_493);
        assert_eq!(t.kills_per_hour, 506);
        assert_eq!(t.pokeballs, Some(48));
        assert_eq!(t.potions, Some(2));
        assert_eq!(t.revives, Some(44));
    }

    /// Texto que o jogo mostra no Modo Economia (versão 1.595), com o cartão da equipe antes.
    const ECONOMIA: &str = "_kenai\nNv 407\nEQUIPE\ni\nTyranitar Nv 350\nPEDRA\nSOMBRIO\npoder 12.345\n\
        1200 / 2000\n123 / 456 xp\nGengar Nv300\ni\nMr. Mime Nv120\ni\nPokedex\nMODO ECONOMIA\n\
        Dragonite · Outland 2 · nível 290\nLIGAR A CENA\nSESSÃO\nXP\n+1.348,3%\n+200%\n7:56\ncaçando\n\
        COPIAR\nRESET\nXP TREINADOR\n9.243.588\n69.873.525/h\nNv 408 em 1 h 2 min\nXP POKEMON\n4.000.000\n\
        30.000.000/h\nLUCRO LÍQUIDO\n-69.253\n-523.493/h\n−80.000 em gastos\nABATES\n67\n506/h\n\
        um a cada 7 s\nCAPTURAS\n2\n15/h\nAUTOMAÇÕES\n";

    #[test]
    fn reads_what_is_needed_to_measure_a_hunt() {
        let t = parse_hud_snapshot(1, "", ECONOMIA);
        assert_eq!(t.hunt, "Dragonite · Outland 2");
        let m = t.meter.unwrap();
        assert_eq!(t.place, Place::Hunt { name: "Dragonite · Outland 2".into(), level: 290 });
        assert_eq!((t.active.name.as_str(), t.active.level, t.active.card), ("Tyranitar", 350, None));
        assert_eq!(t.active.types, [12, 15]);
        assert_eq!(m.xp_bonus, 1348.3);
        assert_eq!((m.xp, m.coins, m.kills), (9_243_588, Some(-69_253), 67));
    }

    #[test]
    fn reads_the_session_panel_too() {
        let sessao = "_kenai\nNv 407\nMr. Mime Nv 120\npoder 900\nLarvitar · nível 290\nSESSÃO\nCOPIAR\nRESET\nXP\n+50%\n\
            TREINADOR\nXP treinador\n9.243.588\n69.873.525/h\nXP pokemon\n4.000.000\n30.000.000/h\nGold\n149.253\n\
            1.100.000/h\nPokemon abatidos\n67\n506/h\nCapturas\n2\nCUSTOS\nGold gasto\n−80.000\n600.000/h\n\
            Lucro líquido\n69.253\n523.493/h\n";
        let t = parse_hud_snapshot(1, "", sessao);
        let m = t.meter.unwrap();
        assert_eq!((m.xp, m.coins, m.kills, m.xp_bonus), (9_243_588, Some(69_253), 67, 50.0));
        assert_eq!(t.active.name, "Mr. Mime");
    }

    #[test]
    fn reads_the_strength_on_the_card() {
        let le = |nome: &str, selos: &str| {
            let texto = ECONOMIA.replace("Tyranitar Nv 350", nome).replace("poder 12.345\n", &format!("poder 12.345\n{selos}\n"));
            parse_hud_snapshot(1, "", &texto).active
        };
        let comum = Some(Card::new(2, 1.6, 162.0, false, false));
        assert_eq!(le("Tyranitar Nv 350", "P2 IV 162 Q 1,600 N 3,704").card, comum);
        // Cada selo pode vir em uma linha, ou colado no outro.
        assert_eq!(le("Tyranitar Nv 350", "P2\nIV 162\nQ 1,600\nN 3,704").card, comum);
        assert_eq!(le("Tyranitar Nv 350", "P2IV 162Q 1,600N 3,704").card, comum);
        assert_eq!(le("Mewtwo Nv 350", "P2 IV 162 Q 1,600 GLITCH").card, Some(Card::new(2, 1.6, 162.0, false, true)));
        let shiny = le("✨ Shiny Tyranitar+5▼ Nv 350", "P2 IV 162 Q 1,600 N 3,704");
        assert_eq!((shiny.name.as_str(), shiny.level), ("✨ Shiny Tyranitar", 350));
        assert_eq!(shiny.card, Some(Card::new(2, 1.6, 162.0, true, false).with_marks(5, true)));
        assert_eq!(le("Tyranitar Nv 350", "P2 IV 162").card, None);
    }

    #[test]
    fn center_and_arenas_are_not_hunts() {
        let em = |lugar: &str| {
            let texto = ECONOMIA.replace("Dragonite · Outland 2 · nível 290", lugar);
            // Uma mensagem de outro jogador não pode virar hunt.
            parse_hud_snapshot(1, "", &format!("{texto}09:33 fulano [12]: Larvitar · nível 290\n")).place
        };
        assert_eq!(em("Centro Pokemon · Cerulean"), Place::Center);
        assert_eq!(em("Arena · Mewtwo · Nv 500"), Place::Other);
        assert_eq!(em("Safari · ⏱ 12:30 · 4 capturas"), Place::Other);
    }

    #[test]
    fn reads_the_type_of_the_day() {
        let read = |extra: &str| parse_hud_snapshot(1, "", &format!("{ECONOMIA}{extra}")).day_type;
        assert_eq!(read("TIPAGEM DO DIA\n5 h 12 min\nDia de Avalanche\nPEDRA\n2× mais fortes nas hunts do Mapa\n"), Some(12));
        assert_eq!(read(""), None);
    }

    #[test]
    fn reads_the_map_list() {
        // Texto que a lista do Mapa mostra, com os estilos do jogo.
        let lista = "POKEMON\nNÍVEL\nTIPO\nLarvitar\nNv 290\nROCK\nGROUND\nCAÇANDO\nCAÇAR\n▸\nPupitar\n\
            também: Larvitar, Tyranitar\nNv 1.300\nROCK\nGROUND\nCAÇAR\n▸\nMr. Mime\nNv 120\nPSYCHIC\nCAÇAR\n▸";
        let area = |name: &str, level, others: &[&str]| Area {
            name: name.into(), level, others: others.iter().map(|o| o.to_string()).collect(),
        };
        assert_eq!(
            read_hunt_list(lista),
            [area("Larvitar", 290, &[]), area("Pupitar", 1_300, &["Larvitar", "Tyranitar"]), area("Mr. Mime", 120, &[])]
        );
        // A equipe e a caixa também mostram nome e nível, mas não são hunts.
        assert!(read_hunt_list("Gengar\nNv 300\nMr. Mime\nNv 120").is_empty());
    }

    #[test]
    fn no_measurement_while_the_account_is_not_playing() {
        assert!(parse_hud_snapshot(1, "", &format!("{ECONOMIA}Sem conexão\n")).meter.is_none());
        assert!(parse_hud_snapshot(1, "", "_kenai\nNv 407\nLarvitar · nível 290\n").meter.is_none());
    }

    #[test]
    fn status_banners_are_recognized() {
        let hud = "_kenai\nNv 407\nXP TREINADOR\n10\n20/h\n";
        let read = |extra: &str| parse_hud_snapshot(1, "", &format!("{hud}{extra}"));
        assert!(read("7:56 reconectando...").is_reconnecting);
        assert!(read("Sem conexão").is_reconnecting);
        assert!(read("Conta aberta em outro lugar\nJogar aqui").is_conflict);
        assert!(read("Esta conta foi aberta em outro aparelho ou aba. Só uma sessão joga por vez").is_conflict);
    }

    #[test]
    fn chat_messages_are_not_status_banners() {
        let hud = "_kenai\nNv 407\nXP TREINADOR\n10\n20/h\n";
        for chat in [
            "09:33 fulano [12]: fui desconectado agora",
            "09:33 [DL] fulano [12]: reconectando...",
            "09:33 fulano [12]:\nconta aberta em outro lugar",
            "09:33 fulano [12]: apareceu conta aberta em outro lugar",
            "sempre fico sem conexão nesse mapa",
        ] {
            let t = parse_hud_snapshot(1, "", &format!("{hud}{chat}"));
            assert!(!t.is_conflict && !t.is_reconnecting, "{chat}");
        }
    }

    #[test]
    fn xp_visibility_is_reported() {
        let hud = "_kenai\nNv 407\nLarvitar · nível 290\n";
        assert!(!parse_hud_snapshot(1, "", hud).xp_visible);
        assert!(parse_hud_snapshot(1, "", &format!("{hud}XP TREINADOR\n0\n0/h")).xp_visible);
    }

    /// O que o script lê com a tela normal do jogo, sem o Modo Economia nem o painel Sessão abertos.
    fn tela_normal() -> Page {
        Page {
            body: "_kenai\nNv 407\nPokedex\nbem-vindo ao chat".into(),
            place: "Larvitar · nível 290".into(),
            card: Some(PageCard {
                name: "Blastoise ".into(),
                hint: "clique para ver a ficha completa".into(),
                level: "Nv 1.384".into(),
                types: vec!["ÁGUA".into()],
                badges: "P2IV 162Q 1,600N 3,704".into(),
                xp: "1.500.000 / 6.000.000 xp".into(),
                ..Default::default()
            }),
            bonus: "XP+1.289,8%+200%".into(),
            trainer_xp: "45,12%".into(),
            day: Some(PageDay { kind: "POISON".into(), shield: true }),
            ..Default::default()
        }
    }

    #[test]
    fn reads_the_game_without_the_session_on_screen() {
        let t = parse_page(1, &tela_normal());
        assert!(t.meter.is_none());
        assert_eq!((t.trainer.as_str(), t.level.as_str(), t.trainer_progress), ("_kenai", "407", Some(0.4512)));
        assert_eq!(t.place, Place::Hunt { name: "Larvitar".into(), level: 290 });
        assert_eq!((t.active.name.as_str(), t.active.level, t.active.progress), ("Blastoise", 1_384, 0.25));
        assert_eq!((t.active.card, t.active.z_move), (Some(Card::new(2, 1.6, 162.0, false, false)), None));
        assert_eq!(t.active.types, [2]);
        assert_eq!(t.xp_bonus, Some(XpBonus { trainer: 1_289.8, pokemon: 200.0 }));
        assert_eq!((t.day_type, t.shielded), (Some(7), Some(true)));
    }

    #[test]
    fn reads_nickname_and_z_move() {
        let mut page = tela_normal();
        let card = page.card.as_mut().unwrap();
        (card.name, card.hint, card.z_move) = ("✨ Shiny Trovão+12▼".into(), "Charizard".into(), "FIRE".into());
        card.hp = "1200 / 4800".into();
        let t = parse_page(1, &page);
        assert_eq!((t.active.name.as_str(), t.active.species.as_str()), ("✨ Shiny Trovão", "Charizard"));
        assert_eq!(t.active.card, Some(Card::new(2, 1.6, 162.0, true, false).with_marks(12, true)));
        assert_eq!(t.active.z_move, Some(ZMove { kind: 1, starter: false }));
        assert_eq!((t.active.refine, t.active.demoralized, t.hp, t.level_xp), (12, true, Some((1_200, 4_800)), Some(6_000_000)));
        let seals = Seals { potency: 2, total_iv: 162.0, quality: 1.6, score: Some(3.704), shiny: true, legendary: false };
        assert_eq!(t.active.seals, Some(seals));
    }

    #[test]
    fn a_closed_page_has_no_pokemon() {
        let page = Page { body: "_kenai\nNv 407\nSem conexão\n".into(), ..tela_normal() };
        assert_eq!(parse_page(1, &page).active, ActivePokemon::default());
        let page = Page { card: None, place: "Centro Pokemon · Cerulean".into(), ..tela_normal() };
        let t = parse_page(1, &page);
        assert_eq!((t.place, t.active.level), (Place::Center, 0));
    }
}
