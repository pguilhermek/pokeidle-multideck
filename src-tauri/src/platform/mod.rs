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
/// só uma marca no botão, sem texto.
const PAGE_TEXT_SCRIPT: &str = r##"(() => {
    const text = document.body ? document.body.innerText || "" : "";
    const vote = document.querySelector("#app:not(.hidden) #btn-votar");
    const nick = document.querySelector("#tr-nick")?.textContent || "";
    const log = document.querySelector("#hud-log");
    const noted = window.__multideckLog ??= { lines: [] };
    if (log && noted.log !== log) {
        noted.log = log;
        new MutationObserver((changes) => {
            for (const c of changes) for (const n of c.addedNodes) noted.lines.push(n.textContent || "");
            noted.lines.splice(0, noted.lines.length - 1000);
        }).observe(log, { childList: true });
    }
    let captures = "";
    try { captures = localStorage.getItem("capturas-hist:" + nick.toLowerCase()) || ""; } catch {}
    const map = text.search(/^pokemon\s+nível\s+tipo$/im);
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
        map: map < 0 ? "" : text.slice(map, map + 30000)
    });
})()"##;
