// Entra só nas cópias que o atualizacao.py compila. Clica na interface de verdade e anota o que viu.
(async () => {
  const espera = (ms) => new Promise((r) => setTimeout(r, ms));
  while (!state.sessionReady) await espera(100);
  const versao = state.update.current;
  const passos = [];
  const anota = async (passo) => {
    passos.push(passo);
    const cfg = await invoke("get_config");
    cfg.nicknames[3] = JSON.stringify({ versao, passos, contas: state.slots.filter((s) => s.running).map((s) => s.id) });
    await invoke("save_config", { config: cfg });
  };
  if (versao === "0.0.2") return anota("abriu a versão nova");
  await startSlot(1);
  await startSlot(3);
  while (state.update.phase !== "ready" || !state.slots[2].hunting) await espera(200);
  await anota("baixou");
  if (state.config.nicknames[1] === "agora") {
    $("btnUpdate").click();
    await espera(1000);
    $("btnUpdateNow").click();
  } else {
    $("btnUpdateOnClose").click();
    await espera(1000);
    await window.__TAURI__.window.getCurrentWindow().close();
  }
})();
