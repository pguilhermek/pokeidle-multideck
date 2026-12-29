# PokeIdle MultiDeck

Gerenciador multi-contas leve para **pokeidle.io** para **Windows e Linux**, construído em **Tauri v2 (Rust + motor web do sistema: WebView2 no Windows, WebKitGTK no Linux)**, otimizado para PCs com **8 GB de RAM (~6–7 GB utilizáveis)**.

## Recursos incluídos
- **4 sessões 100% isoladas** (`slot-1` a `slot-4`) + sessão isolada para **Lives** (`Twitch` / `Kick`) salvas em `%APPDATA%\PokeIdleMulti\profiles\` (Windows) ou `~/.local/share/pokeidle-multideck/profiles/` (Linux).
- **Inicialização sob demanda:** slots desligados consomem **0 MB de RAM**.
- **Layouts flexíveis:** `1×1`, `1×2`, `2×1`, `2×2` e `1+3` (1 conta principal + 3 laterais estilo streamer).
- **Controles individuais por conta:** Iniciar/Desligar, Reload, Mudo nativo, Zoom (`50%`–`150%`), **Eco RAM** (só no Windows), Apelido e Home.
- **Reduzir animações** (só no Linux, ligado por padrão): pede ao jogo para dispensar animações decorativas, o que deixa a tela bem mais fluida no WebKitGTK.
- **Stand-by automático:** só a conta na tela é desenhada. As outras, e todas quando o app vai para a bandeja, continuam conectadas gastando o mínimo de processamento. No KDE com Wayland, minimizar não ativa o stand-by; use o `X`.
- **Segundo plano & System Tray:** fechar no `X` minimiza para a bandeja mantendo os timers das contas em velocidade normal.
- **Painel Unificado (somente leitura):** lê `XP/h`, `Lucro/h`, `Abates/h`, nível, hunt e suprimentos (Pokébolas/Poções/Revives) diretamente do HUD visível.
- **Watchdog & Alertas (notificação do sistema + Discord Webhook):**
  - Alerta em **"Conta aberta em outro lugar"** (nunca clica sozinho em *Jogar aqui*).
  - Alerta em **"reconectando..."** / desconexão + **Auto-Reload seguro** opcional em abas travadas/brancas.
  - Alerta de **Produção Parada** (X minutos sem ganho de XP) e **Suprimentos Baixos**.
- **Modo Privacidade / Streamer:** oculta apelidos/nomes nas barras do app.

## Como abrir no Windows
Clique duas vezes em `Abrir-PokeIdle-MultiDeck.bat` ou execute:
```powershell
.\src-tauri\target\debug\pokeidle-multideck.exe
```

## Como rodar no Linux (em desenvolvimento)
Testado no Debian 13 com KDE. Precisa do WebKitGTK 2.42 ou mais novo. Ainda não há pacotes prontos (`.deb`/`.rpm`).
```bash
sudo apt install rustup pkg-config build-essential libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev
rustup default stable
cd src-tauri
cargo run
```
No GNOME sem extensão de bandeja, desligue "Minimizar para a bandeja" nas configurações: sem o ícone, não há como reabrir a janela.

## Como gerar versão Release no Windows (executável compacto ~4-5 MB)
```powershell
cd src-tauri
cargo build --release -j 2
```
O executável final será gerado em `src-tauri\target\release\pokeidle-multideck.exe`.

## Testes
```bash
cd src-tauri
cargo test -p pokeidle-core
```
Rode antes de cada commit. Os testes cobrem a leitura do HUD, o watchdog, as contas do medidor de RAM e o padrão de código que congelava o botão **Iniciar**. Eles não abrem o app: depois de atualizar, clique em **Iniciar** e em **Lives** para conferir.
