//! Tudo o que muda entre Windows e Linux fica aqui, com as mesmas funções nos dois arquivos.
//! O resto do app não deve ter `#[cfg(windows)]` nem `#[cfg(target_os = "linux")]`.
use serde::Serialize;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use self::linux::*;
#[cfg(windows)]
pub use self::windows::*;

#[derive(Debug, Clone, Default, Serialize)]
pub struct SystemStats {
    pub ram_free_gb: f64,
    pub ram_total_gb: f64,
    /// Soma do app com os processos do motor web que ele abriu.
    pub app_ram_mb: f64,
    pub biggest_process_mb: f64,
    /// Tempo de processador somado de todos eles desde que abriram.
    pub app_cpu_secs: f64,
}

/// O que este sistema oferece, para a interface esconder o que não funciona nele.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Features {
    /// "Eco RAM" por conta.
    pub eco_mode: bool,
    /// A mudança em "Reduzir animações" só vale depois de reabrir o app.
    pub reduce_animations_on_restart: bool,
}

/// No Windows, quando dá certo, o app já terminou antes de alguém ler este resultado.
#[cfg_attr(windows, allow(dead_code))]
pub enum InstallOutcome {
    Installed,
    Failed(String),
}

/// Leitura somente de texto: nunca altera a página nem simula cliques.
///
/// O registro da hunt só mostra 6 linhas e perderia quedas entre duas leituras, então um observador anota
/// as linhas que o jogo escreve ali, e cada leitura leva as anotadas. As capturas vêm do histórico que o
/// jogo grava, que existe mesmo com os avisos dele desligados.
///
/// A lista do Mapa vai à parte porque fica no fim da página, depois do chat. O voto disponível é
/// só uma marca no botão, sem texto. O cartão do Pokemon, a hunt, os bônus e a tipagem do dia vêm das
/// peças que o jogo mantém prontas, para o HxH funcionar com qualquer janela aberta no jogo.
const PAGE_TEXT_SCRIPT: &str = r##"(() => {
    const text = document.body ? document.body.innerText || "" : "";
    const vote = document.querySelector("#app:not(.hidden) #btn-votar");
    const nick = document.querySelector("#tr-nick")?.textContent || "";
    const log = document.querySelector("#hud-log");
    const noted = window.__multideckLog ??= { lines: [] };
    if (log && noted.log !== log) {
        noted.log = log;
        new MutationObserver((changes) => {
            for (const c of changes) for (const n of c.addedNodes) noted.lines.push({ at: Date.now(), text: n.textContent || "" });
            noted.lines.splice(0, noted.lines.length - 1000);
        }).observe(log, { childList: true });
    }
    let captures = "";
    try { captures = localStorage.getItem("capturas-hist:" + nick.toLowerCase()) || ""; } catch {}
    const map = text.search(/^pokemon\s+nível\s+tipo$/im);
    const read = (selector, root = document) => root?.querySelector(selector)?.textContent?.trim() || "";
    const card = document.querySelector("#ativo-card:not(.vazio)");
    const name = [...(card?.querySelector(".ativo-nome")?.childNodes || [])].filter((n) => !n.classList?.contains("ativo-nv"));
    const day = document.querySelector("#cena-dia-tipo:not(.hidden)");
    const sheet = document.querySelector("#ficha:not(.hidden) #ficha-corpo");
    const all = (selector) => [...(sheet?.querySelectorAll(selector) || [])];
    return JSON.stringify({
        title: document.title || "",
        body: text.slice(0, 6000),
        nick,
        captures,
        log: noted.lines.splice(0),
        vote: vote && {
            nick,
            open: vote.classList.contains("tem-voto"),
            wait: document.querySelector("#vt-corpo .vt-estado.esperando")?.textContent || ""
        },
        map: map < 0 ? "" : text.slice(map, map + 30000),
        trainer: read("#tr-nick"),
        trainer_level: read("#tr-level"),
        trainer_xp: read("#tr-xp-txt"),
        place: read("#hud-hunt"),
        bonus: read("[data-bxp-host] .bxp-total"),
        day: day && { kind: day.dataset.tipo || "", shield: !!day.querySelector(".dia-escudo-selo") },
        sheet: sheet && {
            id: all(".txt-num").map((n) => n.textContent.trim()).find((id) => /^#\d+$/.test(id)) || "",
            ivs: [...(sheet.querySelector(".fi-stats-duo")?.querySelectorAll(".fi-iv") || [])].map((n) => n.textContent),
            refine: all(".fi-stats-refino .fi-refino-bt").map((b) => [b.dataset.stat || "", read(".fi-refino-mais", b.parentElement)])
        },
        card: card && {
            id: card.dataset.id || "",
            name: name.map((n) => n.textContent).join(""),
            hint: card.title.split("\n")[0],
            level: read(".pl-lv", card),
            types: [...card.querySelectorAll(".ativo-sub .tipo")].map((t) => t.textContent),
            badges: read(".pk-selos", card),
            xp: read(".barra.xp span", card),
            z_move: read(".ativo-sub .tm-selo:not(.aoe)", card),
            hp: read(".barra.hp span", card),
            area_move: !!card.querySelector(".ativo-sub .tm-selo.aoe"),
            starter_z: !!document.querySelector('#golpes-lista [data-golpe^="TM "]')
        }
    // Um texto cortado no meio de um emoji do chat deixa metade dele, e a leitura inteira seria recusada.
    }, (_, value) => typeof value === "string" ? value.replace(/\p{Surrogate}/gu, "") : value);
})()"##;
