//! Regras das janelas que as páginas pedem para abrir.

/// Endereços da interface do app. Uma página de fora aberta neles ganharia os comandos internos.
pub fn is_app_address(scheme: &str, domain: Option<&str>) -> bool {
    matches!(scheme, "tauri" | "ipc" | "asset") || domain.is_some_and(|d| d.ends_with(".localhost"))
}

pub fn can_open(scheme: &str, domain: Option<&str>) -> bool {
    matches!(scheme, "http" | "https" | "blob" | "about") && !is_app_address(scheme, domain)
}

/// O site vem primeiro porque a janela não tem barra de endereço: é o que mostra à pessoa onde
/// ela está antes de digitar uma senha, e o título escolhido pela página não consegue imitá-lo.
pub fn window_title(site: &str, page_title: &str, account: &str) -> String {
    [site, page_title, account].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_abre_enderecos_da_internet() {
        for (scheme, domain) in [("https", Some("pokeidle.io")), ("http", None), ("about", None), ("blob", None)] {
            assert!(can_open(scheme, domain), "{scheme} {domain:?}");
        }
        for (scheme, domain) in [
            ("tauri", Some("localhost")),
            ("http", Some("tauri.localhost")),
            ("https", Some("ipc.localhost")),
            ("file", None),
            ("javascript", None),
        ] {
            assert!(!can_open(scheme, domain), "{scheme} {domain:?}");
        }
    }

    #[test]
    fn titulo_comeca_pelo_site() {
        assert_eq!(window_title("discord.com", "pokeidle.io", "Slot 1"), "discord.com · pokeidle.io · Slot 1");
        assert_eq!(window_title("", "Chat", "Slot 1"), "Chat · Slot 1");
    }
}
