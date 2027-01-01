# Guia de desenvolvimento

Como rodar o PokeIdle MultiDeck a partir do código, testar e publicar.

## Preparar o ambiente

### Debian e Ubuntu

Precisa do WebKitGTK 2.42 ou mais novo.

```bash
sudo apt install rustup pkg-config build-essential libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev
rustup default stable
```

### Windows

Instale o [Rust](https://rustup.rs/) e as ferramentas de C++ do Visual Studio que o instalador do Rust indica. O WebView2 já vem no Windows 11 e na maioria dos Windows 10.

## Rodar

```bash
cd src-tauri
cargo run
```

No Windows, depois de compilado, `Abrir-PokeIdle-MultiDeck.bat` abre essa mesma cópia.

A cópia de desenvolvimento usa **a mesma pasta de dados** do app instalado, com os mesmos logins. Se um já estiver aberto, abrir o outro só traz a janela do primeiro.

## Onde fica cada coisa

| Pasta | O que tem |
|---|---|
| `ui/` | Interface: HTML, CSS e JavaScript puros, sem etapa de compilação |
| `src-tauri/src/lib.rs` | Janela, contas, organização da tela, bandeja e comandos da interface |
| `src-tauri/src/platform/` | Tudo o que muda entre Windows e Linux, com as mesmas funções nos dois |
| `src-tauri/core/` | Regras sem janela: leitura do HUD, rendimento por hunt, registro do HxH, alertas e medidor de memória |
| `scripts/latest_json.py` | Gera o arquivo que o app consulta para achar versões novas |
| `tests/e2e/` | Teste do app de verdade com quatro contas |
| `.github/workflows/` | Testes, instaladores e publicação |

Duas regras que o código segue:

- **O app só lê a página do jogo.** Nada que clique, digite ou jogue pelo usuário, porque os [termos do jogo](https://pokeidle.io/terms) proíbem.
- **Código específico de um sistema fica em `platform/`.** O resto não deve ter `#[cfg(windows)]` nem equivalente.

## Testar

```bash
cd src-tauri && cargo test -p pokeidle-core   # regras: HUD, alertas e medidor de memória
python3 tests/e2e/run.py                      # app de verdade, na raiz do projeto
```

O segundo teste compila uma cópia separada, com dados próprios, e abre quatro contas em uma página local que imita o HUD. Ele confere stand-by, bandeja, leitura, alertas e configurações. Não acessa as suas contas.

- `--rapido` reaproveita a última cópia compilada.
- No Wayland, deixe a tela desbloqueada: bloqueada, nada é desenhado.
- Para testar no X11: `GDK_BACKEND=x11 python3 tests/e2e/run.py`.

O `tests/e2e/atualizacao.py` instala uma versão e a atualiza para outra. Ele troca o app instalado na máquina, então só roda no GitHub.

O GitHub roda todos os testes no Windows e no Linux a cada envio para a `main` e em cada pull request.

## Chave das atualizações

O app só instala uma atualização assinada com a chave do projeto. Isso é feito uma vez:

1. Gere o par de chaves, com uma senha: `npx @tauri-apps/cli@2 signer generate -w ~/.tauri/pokeidle-multideck.key`
2. Copie o conteúdo de `~/.tauri/pokeidle-multideck.key.pub` para `plugins.updater.pubkey` em `src-tauri/tauri.conf.json`.
3. No GitHub, em *Settings → Secrets and variables → Actions*, crie `TAURI_SIGNING_PRIVATE_KEY`, com o conteúdo do arquivo `.key`, e `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, com a senha.

**Guarde uma cópia do arquivo `.key` e da senha fora do computador, e nunca os envie ao Git.** Sem eles, os apps já instalados não aceitam mais nenhuma versão nova.

## Publicar uma versão

1. Ajuste a versão em `src-tauri/tauri.conf.json` e `src-tauri/Cargo.toml`, e descreva as mudanças em `CHANGELOG.md`.
2. Envie para a `main` e espere os testes passarem.
3. Crie a tag com o mesmo número:

   ```bash
   git tag v0.2.0
   git push origin v0.2.0
   ```

O GitHub repete os testes, gera e assina os instaladores, instala e abre cada um, e só então publica. O `latest.json` publicado junto é o que faz os apps instalados perceberem a versão nova.
