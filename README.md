# PokeIdle MultiDeck

Gerenciador multi-contas leve para **pokeidle.io** para **Windows e Linux**, construído em **Tauri v2 (Rust + motor web do sistema: WebView2 no Windows, WebKitGTK no Linux)**, otimizado para PCs com **8 GB de RAM (~6–7 GB utilizáveis)**.

## Recursos incluídos
- **4 sessões 100% isoladas** (`slot-1` a `slot-4`) + sessão isolada para **Lives** (`Twitch` / `Kick`) salvas em `%APPDATA%\PokeIdleMulti\profiles\` (Windows) ou `~/.local/share/pokeidle-multideck/profiles/` (Linux).
- **Inicialização sob demanda:** slots desligados consomem **0 MB de RAM**.
- **Layouts flexíveis:** `1×1`, `1×2`, `2×1`, `2×2` e `1+3` (1 conta principal + 3 laterais estilo streamer).
- **Controles individuais por conta:** Iniciar/Desligar, Reload, Mudo nativo, Zoom (`50%`–`150%`), **Eco RAM** (só no Windows), Apelido e Home.
- **Reduzir animações** (ligado por padrão): pede ao jogo para dispensar animações decorativas. No Linux, deixa a tela bem mais fluida.
- **Stand-by automático:** só a conta na tela é desenhada. As outras, e todas quando o app vai para a bandeja, continuam conectadas gastando o mínimo de processamento. No KDE com Wayland, minimizar não ativa o stand-by; use o `X`.
- **Segundo plano & System Tray:** fechar no `X` minimiza para a bandeja mantendo os timers das contas em velocidade normal.
- **Painel Unificado (somente leitura):** lê `XP/h`, `Lucro/h`, `Abates/h`, nível, hunt e suprimentos (Pokébolas/Poções/Revives) diretamente do HUD visível.
- **Watchdog & Alertas (notificação do sistema + Discord Webhook):**
  - Alerta em **"Conta aberta em outro lugar"** (nunca clica sozinho em *Jogar aqui*).
  - Alerta em **"reconectando..."** / desconexão + **Auto-Reload seguro** opcional em abas travadas/brancas.
  - Alerta de **Produção Parada** (X minutos sem ganho de XP) e **Suprimentos Baixos**.
- **Modo Privacidade / Streamer:** oculta apelidos/nomes nas barras do app.

## Instalar
Baixe o arquivo do seu sistema na página de *Releases* do GitHub:
- **Windows:** `-setup.exe`. Os logins e as configurações de versões anteriores são mantidos.
- **Debian e Ubuntu:** `.deb`, com `sudo apt install ./arquivo.deb`.
- **Fedora:** `.rpm`, com `sudo dnf install ./arquivo.rpm`.

## Rodar a partir do código no Linux
Precisa do WebKitGTK 2.42 ou mais novo.
```bash
sudo apt install rustup pkg-config build-essential libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev
rustup default stable
cd src-tauri
cargo run
```
No GNOME sem extensão de bandeja, abra o app de novo pelo menu para trazer a janela de volta.

## Rodar a partir do código no Windows
```powershell
cd src-tauri
cargo run
```
Depois de compilado, `Abrir-PokeIdle-MultiDeck.bat` abre essa mesma cópia.

## Testes
```bash
cd src-tauri && cargo test -p pokeidle-core   # regras: HUD, watchdog e medidor de RAM
python3 tests/e2e/run.py                      # o app de verdade, com 4 contas (rode na raiz do projeto)
```
O segundo abre uma cópia de teste do app, com dados separados dos seus, e confere o início das contas, o stand-by, a bandeja, a leitura do HUD, os alertas e as configurações. O GitHub roda os dois no Windows e no Linux a cada envio.

## Publicar uma versão
1. Ajuste a versão em `src-tauri/tauri.conf.json` e `src-tauri/Cargo.toml` e descreva as mudanças em `CHANGELOG.md`.
2. Envie para a `main` e espere os testes passarem.
3. Crie a tag: `git tag v0.1.0 && git push origin v0.1.0`. O GitHub gera, instala, testa e publica os pacotes.
