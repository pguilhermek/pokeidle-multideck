//! Trava de segurança contra o congelamento do botão "Iniciar".
//!
//! No Windows, criar uma WebView dentro de um comando síncrono do Tauri congela o app
//! inteiro: o comando ocupa a thread da janela, e a criação precisa dela para terminar.
//! Este teste lê o código-fonte e falha se alguém reintroduzir esse padrão.
//! Ele não abre o app, então não substitui clicar em "Iniciar" antes de publicar.
use regex::Regex;
use std::{fs, path::Path};

/// Trechos que só podem rodar fora da thread da janela.
const BLOQUEIAM: [&str; 3] = [".add_child(", "WebviewWindowBuilder::new(", "webview_ops.lock("];

/// `run` monta a janela na inicialização. `open_requested_window` responde a um pop-up, fora de
/// qualquer comando e só se nenhuma outra WebView estiver sendo criada; o teste e2e abre pop-ups no Windows e confere que o app não congela.
const PERMITIDAS: [&str; 2] = ["run", "open_requested_window"];

fn funcoes_perigosas(source: &str) -> Vec<String> {
    let source = source.replace("\r\n", "\n");
    let head = Regex::new(r"(?m)^(?:pub(?:\([a-z]+\))? )?(async )?fn (\w+)").unwrap();
    head.captures_iter(&source)
        .filter_map(|c| {
            let rest = &source[c.get(0).unwrap().start()..];
            let body = &rest[..rest.find("\n}").unwrap_or(rest.len())];
            let blocks = BLOQUEIAM.iter().any(|b| body.contains(b));
            (blocks && c.get(1).is_none() && !PERMITIDAS.contains(&&c[2])).then(|| c[2].to_string())
        })
        .collect()
}

#[test]
fn webviews_so_sao_criadas_em_comandos_async() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src");
    let mut criadores = 0;
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "rs") {
            let source = fs::read_to_string(&path).unwrap();
            criadores += source.matches(".add_child(").count();
            let ruins = funcoes_perigosas(&source);
            assert!(
                ruins.is_empty(),
                "{}: {ruins:?} precisa ser `async fn`, senão o app congela no Windows",
                path.display()
            );
        }
    }
    assert!(criadores >= 3, "o teste não encontrou mais onde as WebViews são criadas; atualize-o");
}

#[test]
fn detector_reconhece_o_codigo_que_congelava() {
    let antigo = "#[tauri::command]\nfn start_slot(app: AppHandle) {\n    win.add_child(x);\n}\n";
    assert_eq!(funcoes_perigosas(antigo), ["start_slot"]);
    assert_eq!(funcoes_perigosas(&antigo.replace('\n', "\r\n")), ["start_slot"]);
    assert!(funcoes_perigosas(&antigo.replace("fn start", "async fn start")).is_empty());
}
