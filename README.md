# PokeIdle MultiDeck

Gerenciador multi-contas leve para **pokeidle.io** construído em **Tauri v2 (Rust + Edge WebView2 nativo)**, otimizado para PCs com **8 GB de RAM (~6–7 GB utilizáveis)**.

## Recursos incluídos
- **4 sessões 100% isoladas** (`slot-1` a `slot-4`) + sessão isolada para **Lives** (`Twitch` / `Kick`) salvas em `%APPDATA%\PokeIdleMulti\profiles\`.
- **Inicialização sob demanda:** slots desligados consomem **0 MB de RAM**.
- **Layouts flexíveis:** `1×1`, `1×2`, `2×1`, `2×2` e `1+3` (1 conta principal + 3 laterais estilo streamer).
- **Controles individuais por conta:** Iniciar/Desligar, Reload, Mudo nativo (`WebView2`), Zoom (`50%`–`150%`), **Eco RAM** (`WebView2 Low Memory Target`), Apelido e Home.
- **Segundo plano & System Tray:** fechar no `X` minimiza para a bandeja mantendo os timers ativos (`--disable-background-timer-throttling`).
- **Painel Unificado (somente leitura):** lê `XP/h`, `Lucro/h`, `Abates/h`, nível, hunt e suprimentos (Pokébolas/Poções/Revives) diretamente do HUD visível.
- **Watchdog & Alertas (Windows Toast + Discord Webhook):**
  - Alerta em **"Conta aberta em outro lugar"** (nunca clica sozinho em *Jogar aqui*).
  - Alerta em **"reconectando..."** / desconexão + **Auto-Reload seguro** opcional em abas travadas/brancas.
  - Alerta de **Produção Parada** (X minutos sem ganho de XP) e **Suprimentos Baixos**.
- **Modo Privacidade / Streamer:** oculta apelidos/nomes nas barras do app.

## Como abrir
Clique duas vezes em `Abrir-PokeIdle-MultiDeck.bat` ou execute:
```powershell
.\src-tauri\target\debug\pokeidle-multideck.exe
```

## Como gerar versão Release (executável compacto ~4-5 MB)
```powershell
cd src-tauri
cargo build --release -j 2
```
O executável final será gerado em `src-tauri\target\release\pokeidle-multideck.exe`.

## Testes
```powershell
cd src-tauri
cargo test -p pokeidle-core
```
Rode antes de cada commit. Os testes cobrem a leitura do HUD, o watchdog e o padrão de código que congelava o botão **Iniciar**. Eles não abrem o app: depois de atualizar, clique em **Iniciar** e em **Lives** para conferir.
