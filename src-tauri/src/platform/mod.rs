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
const PAGE_TEXT_SCRIPT: &str = r#"(() => JSON.stringify({
    title: document.title || "",
    body: document.body ? (document.body.innerText || "").slice(0, 6000) : ""
}))()"#;
