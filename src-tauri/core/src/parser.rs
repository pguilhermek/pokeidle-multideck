use regex::Regex;
use serde::Serialize;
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
    static RE_HUNT: OnceLock<Regex> = OnceLock::new();
    let re_hunt = RE_HUNT.get_or_init(|| Regex::new(r"(?i)([A-Za-zÀ-ÿ0-9\- ]{2,28})[ \t]*[·•][ \t]*n[ií]vel[ \t]*\d+").unwrap());
    if let Some(cap) = re_hunt.captures(trimmed) {
        let mut h = cap[1].trim().to_string();
        if let Some(stripped) = h.strip_prefix("MODO ECONOMIA") {
            h = stripped.trim().to_string();
        }
        t.hunt = h;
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
}
