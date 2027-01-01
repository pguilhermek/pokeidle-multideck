// Entra só na cópia de teste do app, depois do app.js. Usa a interface de verdade e anota em
// que momento cada fase aconteceu; quem confere os resultados é o run.py.
(async () => {
  const espera = (ms) => new Promise((r) => setTimeout(r, ms));
  const janela = window.__TAURI__.window.getCurrentWindow();
  const diario = { fases: {}, erros: [] };

  const grava = async () => {
    const cfg = await invoke("get_config");
    diario.contas = state.slots.map((s) => ({ status: s.status, treinador: s.trainer, nivel: s.level, xp: s.xpPerHour, bolas: s.pokeballs, pocoes: s.potions, revives: s.revives }));
    diario.alertas = state.events.map((e) => ({ conta: e.slot_id, nivel: e.level, texto: e.message }));
    diario.sistema = state.system;
    cfg.nicknames[3] = JSON.stringify(diario);
    await invoke("save_config", { config: cfg });
  };
  // A folga antes de medir deixa a mudança assentar; o intervalo medido é o que o run.py confere.
  const fase = async (nome, folga = 1500, dura = 3000) => {
    diario.passo = nome;
    await espera(folga);
    const inicio = Date.now();
    await espera(dura);
    diario.fases[nome] = [inicio, Date.now()];
    await grava();
  };
  const passo = async (nome, promessa, limite = 20000) => {
    diario.passo = nome;
    grava();
    const r = await Promise.race([promessa.then(() => "ok"), espera(limite).then(() => "travou")]);
    if (r !== "ok") throw new Error(`${nome}: ${r} (${limite} ms)`);
  };
  const mostra = async (layout, conta) => {
    state.layout = layout;
    state.focusedSlot = conta;
    renderAll();
    await syncLayoutToBackend();
  };

  try {
    while (!state.sessionReady) await espera(100);
    // Segunda abertura: só anota o que o app religou sozinho.
    if (state.config.nicknames[1] === "reabrir") {
      diario.passo = "reaberto";
      diario.reabertas = state.slots.filter((s) => s.running).map((s) => s.id);
      diario.foco = state.focusedSlot;
      diario.som = state.slots.map((s) => s.muted);
      diario.hunts = (await invoke("get_hunts", { slotId: 1, trainer: "treinador_teste" })).hunts;
      diario.fim = true;
      await grava();
      return;
    }
    diario.passo = "roteiro começou";
    await grava();
    await espera(500);
    diario.webhook = state.config.discord_webhook_url;
    diario.apelido1 = state.config.nicknames[0];
    for (const id of [1, 2, 3, 4]) {
      await passo(`iniciar conta ${id}`, startSlot(id));
      if (!state.slots[id - 1].running) throw new Error(`conta ${id} não iniciou`);
    }
    await mostra("1x1", 1);
    // Máquinas lentas e sem placa de vídeo levam vários segundos até o primeiro desenho.
    await fase("so_conta_1", 10000);
    // Com o cartão do Pokemon, o cálculo tem que aparecer antes das 3 hordas.
    for (let i = 0; i < 20 && !diario.cedo?.outlook; i++) {
      await espera(1000);
      diario.cedo = await invoke("get_hunts", { slotId: 1, trainer: "treinador_teste" });
    }
    for (let i = 0; i < 40 && !(diario.semSessao?.outlook?.check?.kills >= 3); i++) {
      await espera(1000);
      diario.semSessao = await invoke("get_hunts", { slotId: 2, trainer: "treinador_dois" });
    }
    await mostra("1x1", 3);
    await fase("so_conta_3");
    await mostra("2x2", 1);
    await fase("quatro_na_tela");
    state.settingsOpen = true;
    await mostra("1x1", 1);
    await fase("configuracoes_abertas");
    state.settingsOpen = false;
    await mostra("1x1", 1);
    await janela.close();
    await fase("na_bandeja");
    // O run.py abre o app de novo, e isso tem que trazer esta mesma janela de volta.
    await passo("voltar da bandeja", (async () => { while (!(await janela.isVisible())) await espera(200); })());
    await fase("voltou_da_bandeja");
    await janela.minimize();
    await fase("minimizada", 6000);
    await janela.unminimize();
    await fase("restaurada", 3000);
    // As contas 1, 2 e 3 abrem uma aba e um pop-up, que se fecham sozinhos, e um chat, que fica.
    const { getAllWindows } = window.__TAURI__.window;
    const soltas = async () => (await getAllWindows()).filter((w) => w.label.startsWith("popup-"));
    const ate = async (quantas) => {
      for (let i = 0; i < 40 && (await soltas()).length !== quantas; i++) await espera(250);
      return (await soltas()).map((w) => w.label);
    };
    diario.passo = "popups";
    await grava();
    // Cada leitura abre no máximo uma janela por conta; a pausa dá tempo de a anterior abrir.
    for (let i = 0; i < 16; i++) {
      await espera(1500);
      await invoke("poll_now");
    }
    await espera(2000);
    diario.janelas = { abertas: await ate(3) };
    diario.janelas.titulos = await Promise.all((await soltas()).map((w) => w.title()));
    for (const w of await soltas()) if (!w.label.startsWith("popup-slot-2-")) await w.close();
    diario.janelas.outras = await ate(1);
    await stopSlot(2);
    diario.janelas.sobraram = await ate(0);
    await grava();
    await invoke("poll_now");
    await fase("conta_2_desligada", 4000);
    diario.hunts = (await invoke("get_hunts", { slotId: 1, trainer: "treinador_teste" })).hunts;
    const telaDaWiki = async () => (await window.__TAURI__.webview.getAllWebviews()).some((w) => w.label === "wiki");
    state.drawer = "wiki";
    renderAll();
    await passo("abrir a wiki", syncLayoutToBackend());
    diario.wikiAberta = await telaDaWiki();
    state.drawer = "dashboard";
    renderAll();
    await passo("fechar a wiki", syncLayoutToBackend());
    await espera(500);
    diario.wikiFechada = !(await telaDaWiki());
    $("btnHxh").click();
    $("btnHxhInfo").click();
    await espera(300);
    diario.hxh = {
      aberto: !$("drawerHxh").classList.contains("hidden"), explica: $("hxhInfo").innerText,
      conta1: $("drawerHxh").innerText,
    };
    // Um erro da interface com um link secreto, um nick e um código junto.
    setTimeout(() => { throw new Error('erro de teste em https://discord.com/api/webhooks/1/segredo para "treinador_teste" token=abc123'); });
    await espera(300);
    const salvaRegistro = async () => {
      $("logStatus").textContent = "";
      $("btnSaveLog").click();
      for (let i = 0; i < 40 && !$("logStatus").textContent; i++) await espera(250);
      return $("logStatus").textContent;
    };
    diario.registro = await salvaRegistro();
    state.focusedSlot = 3;
    renderAll();
    diario.hxh.conta3 = $("drawerHxh").innerText;
    // De volta à conta 1: a próxima leitura salva a conta em foco, e o run.py confere isso ao reabrir.
    state.focusedSlot = 1;
    $("btnCloseHxh").click();
    // A conta 3 trava de vez. O vigia espera 60 s antes de agir, e todas precisam voltar.
    const recarregou = () => state.events.some((e) => e.message.includes("não respondia"));
    for (let i = 0; i < 100 && !recarregou(); i++) {
      if (i % 10 === 0) {
        diario.passo = `conta travada ${i}`;
        await grava();
      }
      await espera(1000);
    }
    await fase("depois_de_travar", 12000);
    diario.registroFinal = await salvaRegistro();
  } catch (e) {
    diario.erros.push(String(e));
  }
  diario.fim = true;
  await grava();
})();
