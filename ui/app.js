const { invoke: invokeCommand } = window.__TAURI__.core;

// Falhas da interface vão para o registro do aplicativo, que fica só neste computador.
let lastReported;
function reportError(place, error) {
  if (error !== undefined && error === lastReported) return;
  lastReported = error;
  const message = error?.stack?.includes(error.message) ? error.stack : `${error?.message ?? error} ${error?.stack ?? ""}`;
  invokeCommand("report_ui_error", { place, message }).catch(() => {});
}
window.addEventListener("error", (e) => reportError("script", e.error ?? e.message));
window.addEventListener("unhandledrejection", (e) => reportError("promessa", e.reason));

async function invoke(command, args) {
  try {
    return await invokeCommand(command, args);
  } catch (e) {
    reportError(command, e);
    throw e;
  }
}

const { listen } = window.__TAURI__.event;

const state = {
  layout: "1x1",
  focusedSlot: 1,
  drawer: "none", // "none" | "hxh" | "dashboard" | "lives" | "wiki"
  hxhInfo: false, // explicação da conta aberta
  settingsOpen: false,
  renameModalOpen: false,
  updateModalOpen: false,
  update: null, // resposta de "update_status"
  sessionReady: false,
  privacyMode: false,
  allMuted: false,
  livesLoaded: false,
  wikiOpen: false,
  livesMuted: true,
  livesUrl: "https://www.twitch.tv/directory/all",
  slots: [1, 2, 3, 4].map((id) => ({
    id,
    nickname: "",
    running: false,
    muted: false,
    zoom: 1.0,
    ecoMode: true,
    hunting: false,
    status: "off", // off | loading | ok | warn | err
    statusText: "Desligado",
    trainer: "",
    level: "",
    hunt: "",
    xpPerHour: 0,
    xpPerHourText: "0/h",
    coinsPerHour: 0,
    coinsPerHourText: "0/h",
    killsPerHour: 0,
    capturesPerHour: 0,
    pokeballs: null,
    potions: null,
    revives: null,
    alertFlag: null,
    hunts: [],
    outlook: null, // recomendação, próximas trocas e hunts calculadas
    outlookAt: 0,
    knownHunts: 0,
  })),
  events: [],
  config: null,
  system: { ramFreeGb: 0, ramTotalGb: 0, appRamMb: 0 },
};

const $ = (id) => document.getElementById(id);

function fmtCompact(n) {
  if (!n || isNaN(n)) return "0/h";
  if (n >= 1e9) return (n / 1e9).toFixed(2) + "B/h";
  if (n >= 1e6) return (n / 1e6).toFixed(2) + "M/h";
  if (n >= 1e3) return (n / 1e3).toFixed(1) + "K/h";
  return Math.round(n) + "/h";
}

function visibleSlotIds() {
  const f = state.focusedSlot;
  if (state.layout === "1x1") return [f];
  if (state.layout === "1x2" || state.layout === "2x1") {
    const second = f === 1 ? 2 : f === 2 ? 1 : f === 3 ? 4 : 3;
    return f <= second ? [f, second] : [second, f];
  }
  if (state.layout === "1+3") {
    return [f, ...[1, 2, 3, 4].filter((x) => x !== f)];
  }
  return [1, 2, 3, 4];
}

function slotDisplayName(slot) {
  if (state.privacyMode) return `Conta ${slot.id}`;
  return slot.nickname || slot.trainer || `Conta ${slot.id}`;
}

async function syncLayoutToBackend() {
  const overlayBlocking = state.settingsOpen || state.renameModalOpen || state.updateModalOpen;
  saveSession();
  try {
    await invoke("update_layout", {
      req: {
        layout: state.layout,
        focused_slot: state.focusedSlot,
        visible_slots: visibleSlotIds(),
        drawer: state.drawer,
        overlay_open: overlayBlocking,
        lives_loaded: state.livesLoaded,
      },
    });
  } catch (e) {
    console.error("update_layout error:", e);
  }
  await syncWiki();
}

// Trocar de painel fecha a Wiki, para ela não gastar memória escondida.
async function syncWiki() {
  const open = state.drawer === "wiki";
  if (open === state.wikiOpen) return;
  state.wikiOpen = open;
  $("wikiStatus").textContent = "Abrindo a Wiki…";
  try {
    await invoke("sync_wiki");
  } catch (e) {
    state.wikiOpen = !open;
    $("wikiStatus").textContent = `Não deu para abrir a Wiki: ${e}`;
  }
}

// Guarda como o app está, para voltar igual depois de fechar ou atualizar.
let lastSession = "";
async function saveSession() {
  if (!state.sessionReady) return; // ainda reabrindo: gravar agora apagaria o que falta reabrir
  const session = {
    layout: state.layout,
    focused_slot: state.focusedSlot,
    accounts: state.slots.map((s) => ({ open: s.running, hunting: s.running && s.hunting, muted: s.muted, zoom: s.zoom })),
  };
  const text = JSON.stringify(session);
  if (text === lastSession) return;
  lastSession = text;
  try {
    await invoke("save_session", { session });
  } catch (e) {
    lastSession = "";
    console.error("save_session error:", e);
  }
}

async function restoreSession() {
  const session = await invoke("get_session");
  const open = state.config.reopen_accounts ? session.accounts.map((a, i) => ({ ...a, id: i + 1 })).filter((a) => a.open) : [];
  state.layout = session.layout;
  for (const a of open) {
    const s = state.slots[a.id - 1];
    s.muted = a.muted || state.config.start_muted;
    s.zoom = a.zoom;
    await startSlot(a.id, a.hunting);
  }
  if (open.length) state.focusedSlot = session.focused_slot;
  state.sessionReady = true;
}

function renderUpdate() {
  const u = state.update;
  if (!u) return;
  const ready = u.phase === "ready" || u.phase === "installing";
  $("btnUpdate").classList.toggle("hidden", !ready);
  $("btnUpdateLabel").textContent = u.install_on_close ? `${u.version} ao fechar` : `Atualizar para ${u.version}`;
  $("btnOpenUpdate").classList.toggle("hidden", !ready);
  $("btnCheckUpdate").disabled = ["checking", "downloading", "installing"].includes(u.phase);

  const texts = {
    idle: "",
    checking: "Procurando…",
    up_to_date: "Você já tem a versão mais nova.",
    downloading: `Baixando a versão ${u.version}…`,
    ready: `A versão ${u.version} está pronta para instalar.`,
    installing: "Instalando…",
  };
  $("updateText").textContent = `Versão instalada: ${u.current}. ${u.error || texts[u.phase]}`;

  if (!ready) return;
  const running = state.slots.filter((s) => s.running);
  $("updateModalTitle").textContent = `Versão ${u.version} pronta`;
  $("updateNotes").textContent = u.notes || "";
  $("updateNotes").classList.toggle("hidden", !u.notes);
  $("updateWarning").textContent = running.length
    ? `Atualizar agora reinicia o app e pausa ${running.length === 1 ? "a conta ligada" : `as ${running.length} contas ligadas`} por alguns segundos.`
    : "Nenhuma conta está ligada agora, então é um bom momento.";
  $("updateError").textContent = u.error || "";
  const busy = u.phase === "installing";
  for (const id of ["btnUpdateLater", "btnUpdateOnClose", "btnUpdateNow"]) $(id).disabled = busy;
  $("btnUpdateNow").textContent = busy ? "Instalando…" : "Atualizar agora";
  $("btnUpdateOnClose").textContent = u.install_on_close ? "Não instalar ao fechar" : "Instalar quando eu fechar";
}

async function toggleUpdateModal(open) {
  state.updateModalOpen = open;
  $("updateModal").classList.toggle("hidden", !open);
  renderUpdate();
  await syncLayoutToBackend();
}

function renderSlotsBar() {
  const bar = $("slotsBar");
  bar.innerHTML = "";
  for (const s of state.slots) {
    const btn = document.createElement("button");
    btn.className = "slot-pill";
    if (s.id === state.focusedSlot) btn.classList.add("focused");
    if (s.running) btn.classList.add("running");
    if (s.status === "err") btn.classList.add("alert");

    const dotClass = s.running ? (s.status === "loading" ? "warn" : s.status) : "off";
    btn.innerHTML = `
      <span class="slot-num">${s.id}</span>
      <span class="status-dot ${dotClass}"></span>
      <span class="slot-label">${slotDisplayName(s)}</span>
    `;
    btn.title = `Slot ${s.id} — ${s.statusText}${s.muted ? " (Mutado)" : ""}`;
    btn.addEventListener("click", () => {
      state.focusedSlot = s.id;
      renderAll();
      syncLayoutToBackend();
    });
    bar.appendChild(btn);
  }
}

function renderFocusBar() {
  const s = state.slots[state.focusedSlot - 1];
  const dotClass = s.running ? (s.status === "loading" ? "warn" : s.status) : "off";
  $("focusDot").className = `status-dot ${dotClass}`;
  $("focusTitle").textContent = `Slot ${s.id} · ${slotDisplayName(s)}`;

  const parts = [s.statusText];
  if (s.running && s.level) parts.push(`Nv ${s.level}`);
  if (s.running && s.hunt) parts.push(s.hunt);
  if (s.running && s.xpPerHour > 0) parts.push(fmtCompact(s.xpPerHour) + " XP");
  $("focusMeta").textContent = parts.join(" · ");

  const toggleBtn = $("btnToggleSlot");
  toggleBtn.textContent = s.running ? "⏹ Desligar" : "▶ Iniciar";
  toggleBtn.className = s.running ? "mini-btn danger" : "mini-btn primary";

  $("btnMuteSlot").textContent = s.muted ? "🔇 Mutado" : "🔊 Som";
  $("btnMuteSlot").className = s.muted ? "mini-btn danger" : "mini-btn";
  $("focusZoom").textContent = `${Math.round(s.zoom * 100)}%`;

  $("btnEcoSlot").textContent = s.ecoMode ? "🍃 Eco RAM: ON" : "🍃 Eco RAM: OFF";
  $("btnEcoSlot").className = s.ecoMode ? "mini-btn on" : "mini-btn";

  ["btnReloadSlot", "btnMuteSlot", "btnZoomOut", "btnZoomIn", "btnZoomReset", "btnEcoSlot", "btnHomeSlot"].forEach(
    (id) => ($(id).disabled = !s.running)
  );
}

function renderViewportBg() {
  const bg = $("viewportBg");
  const layoutClass = state.layout === "1+3" ? "layout-1plus3" : `layout-${state.layout}`;
  bg.className = `viewport-bg ${layoutClass}`;
  bg.innerHTML = "";

  for (const id of visibleSlotIds()) {
    const s = state.slots[id - 1];
    const card = document.createElement("div");
    card.className = "empty-slot-card";
    if (!s.running) {
      card.innerHTML = `
        <h3>Slot ${s.id} — ${slotDisplayName(s)}</h3>
        <p>Login próprio, separado das outras contas. Desligado para economizar RAM até você iniciar.</p>
        <button class="start-big-btn" data-start="${s.id}">▶ Iniciar Conta ${s.id}</button>
      `;
      card.querySelector("[data-start]").addEventListener("click", () => startSlot(s.id));
    } else {
      card.innerHTML = `<h3>Carregando Slot ${s.id}...</h3>`;
    }
    bg.appendChild(card);
  }
}

function renderDashboard() {
  let totalXp = 0;
  let totalCoins = 0;
  let totalKills = 0;
  let active = 0;

  const container = $("dashboardCards");
  container.innerHTML = "";

  for (const s of state.slots) {
    if (s.running) {
      active++;
      totalXp += s.xpPerHour || 0;
      totalCoins += s.coinsPerHour || 0;
      totalKills += s.killsPerHour || 0;
    }

    const card = document.createElement("div");
    card.className = `acc-card ${s.status === "err" ? "err" : s.status === "warn" ? "warn" : ""}`;
    const badgeCls = s.running ? (s.status === "loading" ? "warn" : s.status) : "";

    card.innerHTML = `
      <div class="acc-top">
        <div class="acc-name">
          <span class="status-dot ${s.running ? (s.status === "loading" ? "warn" : s.status) : "off"}"></span>
          <span>#${s.id} ${slotDisplayName(s)}</span>
        </div>
        <span class="acc-badge ${badgeCls}">${s.statusText}</span>
      </div>
      <div class="acc-metrics">
        <div>XP/h: <b>${fmtCompact(s.xpPerHour)}</b></div>
        <div>Lucro/h: <b>${fmtCompact(s.coinsPerHour)}</b></div>
        <div>Nível: <b>${s.level || "--"}</b></div>
        <div>Hunt: <b>${s.hunt || "--"}</b></div>
      </div>
      <div class="acc-supplies">
        <span>🔴 Bolas: <b>${s.pokeballs ?? "--"}</b></span>
        <span>🧪 Poções: <b>${s.potions ?? "--"}</b></span>
        <span>💎 Revives: <b>${s.revives ?? "--"}</b></span>
      </div>
    `;
    card.addEventListener("click", () => {
      state.focusedSlot = s.id;
      renderAll();
      syncLayoutToBackend();
    });
    container.appendChild(card);
  }

  $("sumXpH").textContent = fmtCompact(totalXp);
  $("sumCoinsH").textContent = fmtCompact(totalCoins);
  $("sumKillsH").textContent = fmtCompact(totalKills);
  $("sumActive").textContent = `${active} / 4`;

  $("barTotalXp").textContent = `XP/h: ${fmtCompact(totalXp)}`;
  $("barTotalCoins").textContent = `Lucro/h: ${fmtCompact(totalCoins)}`;
  $("barActiveSlots").textContent = `Contas: ${active}/4`;

  const evList = $("eventsList");
  if (!state.events.length) {
    evList.innerHTML = `<div class="empty-note">Nenhum alerta registrado ainda.</div>`;
  } else {
    evList.innerHTML = state.events
      .slice(0, 40)
      .map(
        (ev) => `
      <div class="event-item ${ev.level}">
        <span class="event-time">${ev.time}</span>
        <b>[Slot ${ev.slot_id}]</b> ${ev.message}
      </div>`
      )
      .join("");
  }
  renderLastAlert();
}

// Um aviso comum sai da barra depois de um tempo: o que ele dizia pode não valer mais.
const ALERT_IN_BAR_MS = 10 * 60 * 1000;

function renderLastAlert() {
  const latest = state.events[0];
  const old = latest && !["err", "warn"].includes(latest.level) && Date.now() - latest.at > ALERT_IN_BAR_MS;
  if (!latest || old) {
    $("barLastAlert").textContent = "🟢 Tudo normal";
    return;
  }
  const icon = latest.level === "err" ? "🔴" : latest.level === "warn" ? "🟡" : "🟢";
  $("barLastAlert").textContent = `${icon} ${latest.time.slice(0, 5)} [S${latest.slot_id}] ${latest.message}`;
}

const HUNT_SOURCE = {
  measuring: () => ["medindo", "Poucos abates medidos: a sorte ainda pesa muito"],
  measured: (h) => [`medido ±${Math.round(h.margin)}%`, "Corrigido pelo que esta conta, ou outra com um Pokemon igual, já mediu lá. A margem diminui com o tempo"],
  calculated: (h) => [`calculado ±${Math.round(h.margin)}%`, "Calculado com as fórmulas do jogo e a força deste Pokemon"],
};

function fmtDuration(secs) {
  const min = Math.max(1, Math.round(secs / 60));
  return min < 60 ? `${min}min` : `${Math.floor(min / 60)}h${String(min % 60).padStart(2, "0")}`;
}

function fmtSigned(n) {
  return n < 0 ? `-${fmtCompact(-n)}` : fmtCompact(n);
}

const fmtXp = (n) => `${fmtCompact(n).replace("/h", "")} XP/h`;
const fmtNumber = (n, digits = 0) => n.toLocaleString("pt-BR", { minimumFractionDigits: digits, maximumFractionDigits: digits });

// "às 03:40", ou "amanhã às 03:40".
function fmtWhen(time) {
  const when = new Date(time);
  const clock = when.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
  const days = Math.round((new Date(time).setHours(0, 0, 0, 0) - new Date().setHours(0, 0, 0, 0)) / 86400000);
  if (days <= 0) return `às ${clock}`;
  return days === 1 ? `amanhã às ${clock}` : `em ${days} dias, às ${clock}`;
}

async function loadHunts(s) {
  const report = await invoke("get_hunts", { slotId: s.id, trainer: s.trainer });
  s.hunts = report.hunts;
  s.outlook = report.outlook;
  s.outlookAt = Date.now();
  s.knownHunts = report.known;
  if (s.id === state.focusedSlot) renderHxh();
}

// Os nomes vêm da página do jogo: entram só como texto, nunca como HTML.
function el(tag, cls, ...content) {
  const node = document.createElement(tag);
  node.className = cls;
  node.append(...content);
  return node;
}

function huntRow(h, left, right, here) {
  const [label, title] = HUNT_SOURCE[h.source](h);
  const source = el("span", `hunt-source ${h.source}`, label);
  source.title = title;
  const coins = h.coins_per_hour == null ? "Coins não medidas" : `${fmtSigned(h.coins_per_hour).replace("/h", "")} Coins/h`;
  return el(
    "div",
    `hunt-item${here ? " here" : ""}`,
    el("span", "hunt-name", `${h.hunt} Nv ${h.level}${here ? " · você está aqui" : ""}`),
    el("span", "hunt-xp", fmtXp(h.xp_per_hour)),
    el("span", "hunt-detail", left),
    el("span", "hunt-detail", coins),
    el("span", "hunt-detail", right),
    source
  );
}

const isHere = (o, h) => !!o.hunt && o.hunt[0] === h.hunt && o.hunt[1] === h.level;

// A próxima troca: onde, em que nível, quando e quanto vai render.
function nextSwitch(s, o) {
  const leg = o.route[0];
  if (!leg) return null;
  const moving = o.advice.target || o.advice.action === "go";
  const [from, to] = leg.between ?? [leg.at_level, leg.at_level];
  const wide = to - from > leg.at_level * 0.05;
  const box = el(
    "div",
    "hxh-next",
    el("span", "hunt-detail", moving ? "Depois dela, troque para" : "Próxima troca"),
    el("span", "hxh-target", `${leg.hunt} Nv ${leg.level}`),
    el("span", "hxh-level", `quando ${o.pokemon} chegar ${wide ? "perto do" : "ao"} Nv ${leg.at_level}`),
    el("span", "hunt-detail", `Daqui a cerca de ${fmtDuration(leg.secs)}, ${fmtWhen(s.outlookAt + leg.secs * 1000)}. Lá vai render ${fmtXp(leg.xp_per_hour)}.`)
  );
  const notes = [];
  if (leg.unlocks_at) notes.push(`Ela libera quando o treinador chegar ao Nv ${leg.unlocks_at}.`);
  if (to > from) {
    notes.push(`O nível ainda pode mudar, entre ${from <= o.pokemon_level ? "agora" : `o Nv ${from}`} e o Nv ${to}. Perto da troca as duas hunts rendem quase o mesmo.`);
    const target = o.ranking.find((h) => h.hunt === leg.hunt && h.level === leg.level);
    if (wide && target?.source !== "measured") notes.push(`Caçar um pouco em ${leg.hunt} diminui essa dúvida, e vale para todas as contas com um ${o.pokemon} igual.`);
  }
  if (notes.length) box.append(el("span", "hunt-detail", notes.join(" ")));
  return box;
}

// Previsto ao lado do real, para a pessoa conferir se o cálculo acerta.
function proof(s, o) {
  const here = o.ranking.find((h) => isHere(o, h));
  if (!here) return null;
  const c = o.check;
  const line = (label, value, note = "") => el("div", "hxh-line", el("span", "", label), el("b", "", value), el("span", "hunt-detail", note));
  const diff = (n) => `${n >= c.measured_xp ? "+" : "-"}${fmtNumber(Math.abs(n / c.measured_xp - 1) * 100, 1)}%`;
  const box = el("div", "hxh-proof");
  box.append(line("Previsto pelo cálculo", fmtXp(c ? c.predicted_xp : here.xp_per_hour), c ? diff(c.predicted_xp) : ""));
  const span = c && (c.secs >= 3300 ? "última hora" : c.secs < 90 ? "último minuto" : `últimos ${fmtDuration(c.secs)}`);
  box.append(line(c ? `Real, ${span}` : "Real", c ? fmtXp(c.measured_xp) : "esperando", c ? `${fmtNumber(c.kills)} abates` : ""));
  if (s.xpPerHour > 0) box.append(line("Na tela do jogo", fmtXp(s.xpPerHour), "média da sessão"));
  let verdict = "Os 3 primeiros abates já começam a confirmar o previsto.";
  if (c) {
    const off = (c.measured_xp / c.predicted_xp - 1) * 100;
    if (c.ready && c.measured_margin > 5) {
      verdict = `Ainda são poucos abates: só pela sorte, o real pode variar uns ${fmtNumber(c.measured_margin)}%. Com uma hora de caça, ele fica firme.`;
    } else if (Math.abs(off) > c.measured_margin) {
      verdict = `Está rendendo ${off < 0 ? "menos" : "mais"} que o previsto. O HxH já usa o valor real nas contas.`;
    } else {
      verdict = c.ready ? "O previsto confere com o real." : "Até aqui confere com o previsto. A cada abate a medida fica mais firme.";
    }
    const level = Math.round(c.pokemon_level);
    if (level !== o.pokemon_level) verdict += ` Os dois são para o Nv ${level} do ${o.pokemon}, a média desse tempo.`;
    if (c.ready && Math.abs(s.xpPerHour / c.measured_xp - 1) > 0.03 && s.xpPerHour > 0) {
      verdict += " A tela do jogo mostra a média desde o último RESET da sessão, por isso é diferente.";
    }
  }
  box.append(el("span", "hunt-detail", verdict));
  return box;
}

// O "i": o que é o HxH e a conta que ele fez, com os números de agora.
function renderHxhInfo(o) {
  const lines = [
    el("p", "", "O HxH compara todas as hunts que o app conhece para o Pokemon que está em campo. Ele diz qual rende mais XP agora e em que nível outra passa a render mais. Quem troca de hunt é você, no jogo."),
  ];
  const ranking = o?.ranking ?? [];
  const here = ranking.find((h) => isHere(o, h));
  const shown = [here, ranking[0]].filter((h, i, all) => h && all.indexOf(h) === i);
  lines.push(el("p", "", el("b", "", "XP/h = abates por hora × XP de cada abate × seu bônus de XP")));
  for (const h of shown) {
    const factor = 1 + o.xp_bonus / 100;
    lines.push(el("p", "hxh-math", el("b", "", `${h.hunt} Nv ${h.level}`), el("br", ""),
      `${fmtNumber(h.kills_per_hour)} × ${fmtNumber(h.xp_per_kill)} × ${fmtNumber(factor, 2)} = ${fmtXp(h.xp_per_hour)}`));
  }
  if (shown.length) {
    const h = shown[0];
    const secs = 3600 / h.kills_per_hour;
    const fight = Math.max(0, secs - o.walk_secs);
    lines.push(el("p", "", `Cada abate em ${h.hunt} leva ${fmtNumber(secs, 1)} s: cerca de ${fmtNumber(Math.min(secs, o.walk_secs), 1)} s andando até o próximo selvagem aparecer e ${fmtNumber(fight, 1)} s de luta.`));
  }
  lines.push(el("p", "", "A luta é simulada golpe a golpe com as fórmulas da Poképédia: nível, IV, refino, qualidade e potência do seu Pokemon, os golpes dele com o tempo de recarga, a vantagem de tipo, a tipagem do dia e a vida e a defesa dos selvagens. O XP de cada abate depende só do nível da hunt."));
  const own = o?.checked_hunts
    ? `${o.checked_hunts === 1 ? "Na hunt que esta conta já mediu" : `Nas ${o.checked_hunts} hunts que esta conta já mediu`}, o previsto errou ${fmtNumber(o.average_error, 1)}% em média.`
    : "Em 12 medidas de contas de verdade, o previsto errou 4% em média e 11% no pior caso.";
  lines.push(el("p", "", `${own} O que a conta mede corrige as próximas previsões, dela e das outras contas com um Pokemon igual.`));
  $("hxhInfo").replaceChildren(...lines);
}

function renderHxh() {
  const s = state.slots[state.focusedSlot - 1];
  const o = s.running ? s.outlook : null;
  $("btnHxh").classList.toggle("due", !!o?.advice.target);
  $("hxhAccount").textContent = `Conta ${s.id}${slotDisplayName(s) === `Conta ${s.id}` ? "" : ` · ${slotDisplayName(s)}`}`;
  $("hxhPokemon").textContent = o ? `${o.pokemon} Nv ${o.pokemon_level}` : "";
  $("hxhInfo").classList.toggle("hidden", !state.hxhInfo);
  $("btnHxhInfo").classList.toggle("on", state.hxhInfo);
  $("btnHxhInfo").setAttribute("aria-expanded", state.hxhInfo);
  renderHxhInfo(o);

  const rows = [];
  const title = (text) => rows.push(el("div", "section-title", text));
  const kills = (h) => `${fmtNumber(h.kills_per_hour)} abates/h`;
  if (!s.running) {
    rows.push(el("div", "empty-note", "Ligue a conta para ver a melhor hunt dela."));
  } else if (!o) {
    rows.push(el("div", "empty-note", "Lendo o Pokemon em campo. Entre na conta e espere alguns segundos."));
  } else {
    rows.push(el("div", `hunt-advice ${o.advice.action}`, el("span", "hunt-name", o.advice.title), el("span", "hunt-detail", o.advice.reason)));
    const notes = [];
    if (o.missing_day_type) notes.push("Falta ler a tipagem do dia: entre em uma hunt ou no Centro Pokemon.");
    if (o.area_move) notes.push("Seu Pokemon tem o golpe de área, que o cálculo não conta. Os abates medidos corrigem isso.");
    if (o.needs_sheet) notes.push(`O cartão do ${o.pokemon} não mostra quanto do IV e do refino está no ataque. Abra a ficha dele no jogo uma vez, com um clique no cartão, e o cálculo fica mais certo.`);
    if (notes.length) rows.push(el("div", "hunt-detail", notes.join(" ")));
    const next = nextSwitch(s, o);
    if (next) rows.push(next);
    const check = proof(s, o);
    if (check) {
      title(`Previsto x real em ${o.hunt[0]}`);
      rows.push(check);
    }
    if (o.ranking.length) {
      title("Melhores hunts agora");
      rows.push(...o.ranking.map((h) => huntRow(h, kills(h), "", isHere(o, h))));
    }
    if (o.route.length > 1) {
      title("Trocas seguintes");
      rows.push(...o.route.slice(1).map((leg) => el("div", "hunt-item",
        el("span", "hunt-name", `Nv ${leg.at_level} → ${leg.hunt} Nv ${leg.level}`), el("span", "hunt-xp", fmtXp(leg.xp_per_hour)),
        el("span", "hunt-detail", `daqui a ${fmtDuration(leg.secs)}`), el("span", "hunt-detail", leg.unlocks_at ? "quando liberar" : ""))));
    }
    const known = `O app conhece ${s.knownHunts === 1 ? "1 hunt" : `${s.knownHunts} hunts`}.`;
    rows.push(el("div", "empty-note", `${known} Para incluir mais, abra o Mapa do jogo em modo Lista, uma vez em cada região.`));
  }
  if (s.hunts.length) {
    title("Última vez em cada hunt");
    rows.push(...s.hunts.map((h) => {
      const exits = h.exits ? ` · ${h.exits === 1 ? "1 volta" : `${h.exits} voltas`} do Centro` : "";
      return huntRow(h, `${h.pokemon ? `com ${h.pokemon}${h.pokemon_level ? ` Nv ${Math.round(h.pokemon_level)}` : ""} · ` : ""}${kills(h)}`, `${fmtDuration(h.secs)}${exits}`, false);
    }));
  }
  $("hxhBody").replaceChildren(...rows);
}

function renderDrawersAndButtons() {
  document.querySelectorAll(".layout-btn").forEach((b) => {
    b.classList.toggle("active", b.dataset.layout === state.layout);
  });
  $("btnHxh").classList.toggle("active", state.drawer === "hxh");
  $("btnDashboard").classList.toggle("active", state.drawer === "dashboard");
  $("btnLives").classList.toggle("active", state.drawer === "lives");
  $("btnWiki").classList.toggle("active", state.drawer === "wiki");
  $("btnPrivacy").classList.toggle("active", state.privacyMode);
  $("btnSettings").classList.toggle("active", state.settingsOpen);
  document.body.classList.toggle("privacy-mode", state.privacyMode);

  $("drawerHxh").classList.toggle("hidden", state.drawer !== "hxh");
  $("drawerDashboard").classList.toggle("hidden", state.drawer !== "dashboard");
  $("drawerLives").classList.toggle("hidden", state.drawer !== "lives");
  $("drawerWiki").classList.toggle("hidden", state.drawer !== "wiki");
  $("livesPlaceholder").classList.toggle("hidden", state.livesLoaded);
  $("settingsOverlay").classList.toggle("hidden", !state.settingsOpen);
  $("btnLiveMute").textContent = state.livesMuted ? "🔇" : "🔊";
}

function renderSystemBar() {
  $("sysRamFree").textContent = `💾 RAM Livre: ${state.system.ramFreeGb.toFixed(2)} / ${state.system.ramTotalGb.toFixed(1)} GB`;
  $("sysRamApp").textContent = `⚡ App: ${state.system.appRamMb.toFixed(0)} MB`;
  renderLastAlert();
}

function renderAll() {
  renderDrawersAndButtons();
  renderSlotsBar();
  renderFocusBar();
  renderViewportBg();
  renderDashboard();
  renderHxh();
  renderSystemBar();
}

async function startSlot(slotId, wasHunting = false) {
  const s = state.slots[slotId - 1];
  s.running = true;
  s.hunting = wasHunting;
  s.status = "loading";
  s.statusText = "Carregando...";
  s.outlook = null;
  state.focusedSlot = slotId;
  renderAll();
  try {
    await invoke("start_slot", { slotId, wasHunting });
    // A página nasce com som, zoom e Eco padrão: reaplica o que os botões mostram.
    await invoke("set_slot_mute", { slotId, muted: s.muted });
    await invoke("set_slot_zoom", { slotId, zoom: s.zoom });
    await invoke("set_slot_eco", { slotId, lowMemory: s.ecoMode });
    await syncLayoutToBackend();
  } catch (e) {
    s.running = false;
    s.status = "err";
    s.statusText = "Erro ao iniciar";
    console.error(e);
    renderAll();
  }
}

async function stopSlot(slotId) {
  const s = state.slots[slotId - 1];
  try {
    await invoke("stop_slot", { slotId });
  } catch (e) {
    console.error(e);
  }
  s.running = false;
  s.status = "off";
  s.statusText = "Desligado";
  s.xpPerHour = 0;
  s.coinsPerHour = 0;
  s.killsPerHour = 0;
  s.capturesPerHour = 0;
  renderAll();
  await syncLayoutToBackend();
}

async function openLiveUrl(url) {
  let normalized = url.trim();
  if (!normalized) return;
  if (!/^https?:\/\//i.test(normalized)) normalized = "https://" + normalized;
  state.livesUrl = normalized;
  $("livesUrlInput").value = normalized;
  state.livesLoaded = true;
  renderDrawersAndButtons();
  await invoke("open_lives", { url: normalized, muted: state.livesMuted });
  await syncLayoutToBackend();
}

async function loadSettingsForm() {
  const cfg = await invoke("get_config");
  state.config = cfg;
  for (let i = 0; i < 4; i++) {
    if (cfg.nicknames && cfg.nicknames[i]) state.slots[i].nickname = cfg.nicknames[i];
    state.slots[i].ecoMode = cfg.low_memory_default;
    state.slots[i].muted = cfg.start_muted;
  }
  $("cfgMinimizeToTray").checked = cfg.minimize_to_tray;
  $("cfgLowMemoryDefault").checked = cfg.low_memory_default;
  $("cfgReduceAnimations").checked = cfg.reduce_animations;
  $("cfgStartMuted").checked = cfg.start_muted;
  $("cfgReopenAccounts").checked = cfg.reopen_accounts;
  $("cfgPollSeconds").value = cfg.poll_seconds;
  $("cfgAlertConflict").checked = cfg.alert_conflict;
  $("cfgAlertDisconnect").checked = cfg.alert_disconnect;
  $("cfgAlertBetterHunt").checked = cfg.alert_better_hunt;
  $("cfgAlertVote").checked = cfg.alert_vote;
  $("cfgAlertFaint").checked = cfg.alert_faint;
  $("cfgNotifyCaptures").checked = cfg.notify_captures;
  $("cfgAlertPotions").checked = cfg.alert_potions;
  $("cfgAlertBalls").checked = cfg.alert_pokeballs;
  $("cfgAlertRevives").checked = cfg.alert_revives;
  $("cfgAutoReloadStuck").checked = cfg.auto_reload_stuck;
  $("cfgDesktopNotif").checked = cfg.desktop_notifications;
  $("cfgIdleMinutes").value = cfg.idle_alert_minutes;
  $("cfgMinPotions").value = cfg.min_potions;
  $("cfgMinBalls").value = cfg.min_pokeballs;
  $("cfgMinRevives").value = cfg.min_revives;
  $("cfgWebhookUrl").value = cfg.discord_webhook_url || "";
}

async function saveSettingsForm() {
  const cfg = {
    minimize_to_tray: $("cfgMinimizeToTray").checked,
    low_memory_default: $("cfgLowMemoryDefault").checked,
    reduce_animations: $("cfgReduceAnimations").checked,
    start_muted: $("cfgStartMuted").checked,
    reopen_accounts: $("cfgReopenAccounts").checked,
    poll_seconds: Math.max(5, Math.min(60, parseInt($("cfgPollSeconds").value, 10) || 10)),
    alert_conflict: $("cfgAlertConflict").checked,
    alert_disconnect: $("cfgAlertDisconnect").checked,
    alert_better_hunt: $("cfgAlertBetterHunt").checked,
    alert_vote: $("cfgAlertVote").checked,
    alert_faint: $("cfgAlertFaint").checked,
    notify_captures: $("cfgNotifyCaptures").checked,
    alert_potions: $("cfgAlertPotions").checked,
    alert_pokeballs: $("cfgAlertBalls").checked,
    alert_revives: $("cfgAlertRevives").checked,
    auto_reload_stuck: $("cfgAutoReloadStuck").checked,
    desktop_notifications: $("cfgDesktopNotif").checked,
    idle_alert_minutes: Math.max(1, Math.min(60, parseInt($("cfgIdleMinutes").value, 10) || 5)),
    min_potions: Math.max(0, parseInt($("cfgMinPotions").value, 10) || 0),
    min_pokeballs: Math.max(0, parseInt($("cfgMinBalls").value, 10) || 0),
    min_revives: Math.max(0, parseInt($("cfgMinRevives").value, 10) || 0),
    discord_webhook_url: $("cfgWebhookUrl").value.trim(),
    nicknames: state.slots.map((s) => s.nickname || ""),
  };
  state.config = cfg;
  await invoke("save_config", { config: cfg });
}

function wireEvents() {
  document.querySelectorAll(".layout-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.layout = btn.dataset.layout;
      renderAll();
      syncLayoutToBackend();
    });
  });

  $("btnHxh").addEventListener("click", () => {
    state.drawer = state.drawer === "hxh" ? "none" : "hxh";
    renderAll();
    syncLayoutToBackend();
  });
  $("btnCloseHxh").addEventListener("click", () => {
    state.drawer = "none";
    renderAll();
    syncLayoutToBackend();
  });
  $("btnHxhInfo").addEventListener("click", () => {
    state.hxhInfo = !state.hxhInfo;
    renderHxh();
  });

  $("btnSaveLog").addEventListener("click", async () => {
    const button = $("btnSaveLog");
    button.disabled = true;
    try {
      const { path, rows } = await invoke("save_log");
      $("logStatus").textContent = rows
        ? `Salvo com ${rows === 1 ? "1 linha" : `${fmtNumber(rows)} linhas`}: ${path}`
        : "Ainda não há nada gravado.";
    } catch (e) {
      $("logStatus").textContent = String(e);
    }
    button.disabled = false;
  });

  $("btnDashboard").addEventListener("click", () => {
    state.drawer = state.drawer === "dashboard" ? "none" : "dashboard";
    renderAll();
    syncLayoutToBackend();
  });
  $("btnCloseDashboard").addEventListener("click", () => {
    state.drawer = "none";
    renderAll();
    syncLayoutToBackend();
  });

  $("btnWiki").addEventListener("click", () => {
    state.drawer = state.drawer === "wiki" ? "none" : "wiki";
    renderAll();
    syncLayoutToBackend();
  });
  $("btnCloseWiki").addEventListener("click", () => {
    state.drawer = "none";
    renderAll();
    syncLayoutToBackend();
  });
  $("btnWikiReload").addEventListener("click", () => invoke("reload_wiki"));

  $("btnLives").addEventListener("click", () => {
    state.drawer = state.drawer === "lives" ? "none" : "lives";
    renderAll();
    syncLayoutToBackend();
  });
  $("btnCloseLives").addEventListener("click", () => {
    state.drawer = "none";
    renderAll();
    syncLayoutToBackend();
  });

  $("btnPrivacy").addEventListener("click", () => {
    state.privacyMode = !state.privacyMode;
    renderAll();
  });

  $("btnMuteAll").addEventListener("click", async () => {
    state.allMuted = !state.allMuted;
    $("btnMuteAll").textContent = state.allMuted ? "🔊" : "🔇";
    for (const s of state.slots) {
      s.muted = state.allMuted;
      if (s.running) await invoke("set_slot_mute", { slotId: s.id, muted: s.muted });
    }
    renderAll();
  });

  $("btnSettings").addEventListener("click", async () => {
    state.settingsOpen = !state.settingsOpen;
    if (!state.settingsOpen) await saveSettingsForm();
    renderAll();
    await syncLayoutToBackend();
  });

  $("btnCloseSettings").addEventListener("click", async () => {
    await saveSettingsForm();
    state.settingsOpen = false;
    renderAll();
    await syncLayoutToBackend();
  });

  $("btnToggleSlot").addEventListener("click", () => {
    const s = state.slots[state.focusedSlot - 1];
    if (s.running) stopSlot(s.id);
    else startSlot(s.id);
  });

  $("btnReloadSlot").addEventListener("click", () => invoke("reload_slot", { slotId: state.focusedSlot }));
  $("btnHomeSlot").addEventListener("click", () => invoke("home_slot", { slotId: state.focusedSlot }));

  $("btnMuteSlot").addEventListener("click", async () => {
    const s = state.slots[state.focusedSlot - 1];
    s.muted = !s.muted;
    await invoke("set_slot_mute", { slotId: s.id, muted: s.muted });
    saveSession();
    renderAll();
  });

  const adjustZoom = async (delta, absolute = null) => {
    const s = state.slots[state.focusedSlot - 1];
    const next = absolute !== null ? absolute : Math.max(0.5, Math.min(1.5, Math.round((s.zoom + delta) * 10) / 10));
    s.zoom = next;
    await invoke("set_slot_zoom", { slotId: s.id, zoom: next });
    saveSession();
    renderFocusBar();
  };
  $("btnZoomOut").addEventListener("click", () => adjustZoom(-0.1));
  $("btnZoomIn").addEventListener("click", () => adjustZoom(0.1));
  $("btnZoomReset").addEventListener("click", () => adjustZoom(0, 1.0));

  $("btnEcoSlot").addEventListener("click", async () => {
    const s = state.slots[state.focusedSlot - 1];
    s.ecoMode = !s.ecoMode;
    await invoke("set_slot_eco", { slotId: s.id, lowMemory: s.ecoMode });
    renderFocusBar();
  });

  $("btnRenameSlot").addEventListener("click", () => {
    const s = state.slots[state.focusedSlot - 1];
    $("renameModalTitle").textContent = `Apelido do Slot ${s.id}`;
    $("renameInput").value = s.nickname || s.trainer || "";
    state.renameModalOpen = true;
    $("renameModal").classList.remove("hidden");
    syncLayoutToBackend();
    $("renameInput").focus();
  });

  $("btnCancelRename").addEventListener("click", () => {
    state.renameModalOpen = false;
    $("renameModal").classList.add("hidden");
    syncLayoutToBackend();
  });

  $("btnSaveRename").addEventListener("click", async () => {
    const s = state.slots[state.focusedSlot - 1];
    s.nickname = $("renameInput").value.trim();
    state.renameModalOpen = false;
    $("renameModal").classList.add("hidden");
    await saveSettingsForm();
    renderAll();
    await syncLayoutToBackend();
  });

  // Atualizações
  $("btnUpdate").addEventListener("click", () => toggleUpdateModal(true));
  $("btnOpenUpdate").addEventListener("click", () => toggleUpdateModal(true));
  $("btnUpdateLater").addEventListener("click", () => toggleUpdateModal(false));
  $("btnCheckUpdate").addEventListener("click", () => invoke("check_update"));
  $("btnUpdateOnClose").addEventListener("click", async () => {
    await invoke("install_update_on_close", { enabled: !state.update.install_on_close });
    await toggleUpdateModal(false);
  });
  $("btnUpdateNow").addEventListener("click", async () => {
    await saveSession();
    // Se falhar, o motivo chega em "update-status" e aparece nesta mesma janela.
    invoke("install_update_now").catch((e) => console.error(e));
  });

  // Lives panel
  $("btnLiveTwitch").addEventListener("click", () => openLiveUrl("https://www.twitch.tv/directory/all"));
  $("btnLiveKick").addEventListener("click", () => openLiveUrl("https://kick.com/browse"));
  $("livesUrlForm").addEventListener("submit", (e) => {
    e.preventDefault();
    openLiveUrl($("livesUrlInput").value);
  });
  $("btnLiveMute").addEventListener("click", async () => {
    state.livesMuted = !state.livesMuted;
    renderDrawersAndButtons();
    if (state.livesLoaded) await invoke("set_lives_mute", { muted: state.livesMuted });
  });
  $("btnLiveReload").addEventListener("click", () => {
    if (state.livesLoaded) invoke("reload_lives");
  });
  $("btnLiveUnload").addEventListener("click", async () => {
    state.livesLoaded = false;
    await invoke("close_lives");
    renderDrawersAndButtons();
    await syncLayoutToBackend();
  });

  // Webhook test
  $("btnToggleWebhookVis").addEventListener("click", () => {
    const inp = $("cfgWebhookUrl");
    inp.type = inp.type === "password" ? "text" : "password";
  });
  $("btnTestWebhook").addEventListener("click", async () => {
    const url = $("cfgWebhookUrl").value.trim();
    const st = $("webhookStatus");
    if (!url) {
      st.textContent = "Cole uma URL de Discord Webhook primeiro.";
      st.style.color = "#f59e0b";
      return;
    }
    st.textContent = "Enviando teste...";
    st.style.color = "#a698c2";
    try {
      await invoke("test_webhook", { url });
      st.textContent = "✅ Mensagem de teste enviada com sucesso!";
      st.style.color = "#22c55e";
    } catch (e) {
      st.textContent = `❌ Falha: ${e}`;
      st.style.color = "#ef4444";
    }
  });

  $("btnRefreshMetrics").addEventListener("click", () => invoke("poll_now"));
  $("btnClearEvents").addEventListener("click", () => {
    state.events = [];
    renderDashboard();
  });
  $("barLastAlert").addEventListener("click", () => {
    state.drawer = "dashboard";
    renderAll();
    syncLayoutToBackend();
  });

  window.addEventListener("resize", () => syncLayoutToBackend());
}

async function init() {
  wireEvents();
  await loadSettingsForm();
  const features = await invoke("platform_features");
  if (features.reduce_animations_on_restart) $("reduceAnimationsNote").textContent = " — vale ao reabrir o app";
  if (!features.eco_mode) {
    $("btnEcoSlot").style.display = "none";
    $("rowLowMemory").style.display = "none";
  }

  await listen("slot-telemetry", ({ payload }) => {
    const s = state.slots[payload.slot_id - 1];
    if (!s || !s.running) return;
    s.status = payload.status;
    s.statusText = payload.status_text;
    if (payload.trainer) s.trainer = payload.trainer;
    if (payload.level) s.level = payload.level;
    if (payload.hunt) s.hunt = payload.hunt;
    s.xpPerHour = payload.xp_per_hour;
    s.coinsPerHour = payload.coins_per_hour;
    s.killsPerHour = payload.kills_per_hour;
    s.capturesPerHour = payload.captures_per_hour;
    s.pokeballs = payload.pokeballs;
    s.potions = payload.potions;
    s.revives = payload.revives;
    // Tela vazia, queda ou login não dizem se havia hunt: vale a última leitura boa.
    if (!payload.is_blank && !payload.is_reconnecting && !payload.is_conflict && !payload.is_login) s.hunting = payload.xp_visible;
    saveSession();
    renderSlotsBar();
    renderFocusBar();
    renderDashboard();
    loadHunts(s);
  });

  await listen("hunts-updated", ({ payload }) => loadHunts(state.slots[payload - 1]));

  await listen("slot-alert", ({ payload }) => {
    state.events.unshift({ ...payload, at: Date.now() });
    if (state.events.length > 80) state.events.pop();
    renderDashboard();
  });

  await listen("system-stats", ({ payload }) => {
    state.system.ramFreeGb = payload.ram_free_gb;
    state.system.ramTotalGb = payload.ram_total_gb;
    state.system.appRamMb = payload.app_ram_mb;
    renderSystemBar();
  });

  await listen("tray-mute-all", async ({ payload }) => {
    state.allMuted = !!payload;
    for (const s of state.slots) {
      s.muted = state.allMuted;
      if (s.running) await invoke("set_slot_mute", { slotId: s.id, muted: s.muted });
    }
    renderAll();
  });

  await listen("update-status", ({ payload }) => {
    state.update = payload;
    renderUpdate();
  });
  state.update = await invoke("update_status");
  renderUpdate();

  renderAll();
  await syncLayoutToBackend();
  await restoreSession();
  renderAll();
  await syncLayoutToBackend();
}

init();
