//! Endereço em que cada conta abre, com ou sem o convite do autor do app.
//!
//! O jogo guarda o código do convite no navegador e só o usa ao criar uma conta. Por isso o
//! convite entra apenas no botão "Criar conta nova", nunca ao abrir uma conta que já existe.

pub const HOME: &str = "https://pokeidle.io/";
pub const INVITE: &str = "https://pokeidle.io/?ref=4P35HR5";

/// Roda antes da página. Tira o convite do endereço se já há uma conta aberta neste espaço
/// ou se a pessoa chegou antes pelo convite de alguém: o jogo trocaria um pelo outro.
const KEEP_EXISTING: &str = r#"(() => {
  try {
    const url = new URL(location.href);
    if (url.hostname !== "pokeidle.io" || url.searchParams.get("ref") !== "4P35HR5") return;
    const saved = localStorage.getItem("pokeidle_ref");
    if (!localStorage.getItem("sessao") && (!saved || saved === "4P35HR5")) return;
    url.searchParams.delete("ref");
    history.replaceState(history.state, "", url);
  } catch (_) {}
})();"#;

/// Com a opção desligada, esquece o convite do autor que o jogo tenha guardado antes.
/// O convite de outra pessoa fica como está.
const FORGET_OURS: &str = r#"(() => {
  try {
    if (location.hostname === "pokeidle.io" && localStorage.getItem("pokeidle_ref") === "4P35HR5")
      localStorage.removeItem("pokeidle_ref");
  } catch (_) {}
})();"#;

/// Endereço e, se preciso, o script que roda antes da página.
pub fn start_page(new_account: bool, use_invite: bool) -> (&'static str, Option<&'static str>) {
    match (new_account, use_invite) {
        (_, false) => (HOME, Some(FORGET_OURS)),
        (true, true) => (INVITE, Some(KEEP_EXISTING)),
        (false, true) => (HOME, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conta_que_ja_existe_abre_sem_convite() {
        assert_eq!(start_page(false, true), (HOME, None));
        assert_eq!(start_page(false, false).0, HOME);
    }

    #[test]
    fn conta_nova_usa_o_convite_so_com_a_opcao_ligada() {
        assert_eq!(start_page(true, true), (INVITE, Some(KEEP_EXISTING)));
        assert_eq!(start_page(true, false), (HOME, Some(FORGET_OURS)));
    }

    #[test]
    fn scripts_usam_o_mesmo_codigo_do_link() {
        let code = format!("\"{}\"", INVITE.split("ref=").nth(1).unwrap());
        assert_eq!(KEEP_EXISTING.matches(&code).count(), 2);
        assert_eq!(FORGET_OURS.matches(&code).count(), 1);
    }
}
