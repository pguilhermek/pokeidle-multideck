// Roda só na tela da Wiki, que não tem login de nenhuma conta. Os textos vêm do próprio jogo
// (`pokepedia.mjs`, o arquivo que desenha o menu Wiki dele), então mudam junto com o jogo.
// `TIPOS` e `POTENCIAS` são colocados antes deste arquivo por `wiki.rs`.
(async () => {
  if (location.pathname !== "/robots.txt") return;
  if (document.readyState === "loading") await new Promise((r) => document.addEventListener("DOMContentLoaded", r));

  const el = (tag, props = {}, ...children) => {
    const node = Object.assign(document.createElement(tag), props);
    node.append(...children);
    return node;
  };
  const CSS = `
    * { box-sizing: border-box; }
    html { color-scheme: dark; scrollbar-color: #433263 transparent; }
    body { margin: 0; background: #130e1d; color: #ded6ee; font: 13px/1.6 "Segoe UI", system-ui, sans-serif; overflow-wrap: break-word; }
    header { position: sticky; top: 0; z-index: 2; display: flex; gap: 6px; padding: 10px 12px; background: #1d152b; border-bottom: 1px solid #433263; }
    input { flex: 1; min-width: 0; height: 32px; padding: 0 10px; background: #130e1d; color: #f3effb; border: 1px solid #433263; border-radius: 6px; font: inherit; }
    input:focus { outline: none; border-color: #b469ff; }
    button { font: inherit; color: inherit; cursor: pointer; text-align: left; background: #271d3a; border: 1px solid #433263; border-radius: 6px; padding: 6px 10px; }
    button:hover, button:focus-visible { background: #33264b; outline: none; border-color: #b469ff; }
    main { padding: 12px 14px 28px; }
    .grupo { margin: 14px 0 6px; color: #f5c542; font-weight: 700; }
    .grupo:first-child { margin-top: 0; }
    .lista { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; }
    .resultado { display: block; width: 100%; margin-bottom: 6px; }
    .resultado b { display: block; color: #fff; }
    .resultado span { display: block; color: #a698c2; font-size: 12px; }
    mark, .achado { background: #5b3a8c; color: #fff; border-radius: 3px; }
    .faltam { margin: 0 0 12px; padding: 8px 10px; background: #2c2312; border-left: 3px solid #f5c542; border-radius: 4px; }
    h2 { margin: 0 0 10px; color: #fff; font-size: 18px; line-height: 1.3; }
    h4 { margin: 18px 0 6px; color: #f5c542; font-size: 14px; }
    p { margin: 0 0 9px; }
    ul, ol { margin: 0 0 9px; padding-left: 20px; }
    li { margin-bottom: 4px; }
    article b { color: #fff; }
    a { color: #c48bff; cursor: pointer; text-decoration: underline; }
    code, pre { font-family: Consolas, monospace; background: #1d152b; border-radius: 4px; }
    code { padding: 1px 4px; }
    pre { padding: 8px 10px; white-space: pre-wrap; }
    table { border-collapse: collapse; width: 100%; margin: 0 0 11px; font-size: 12px; }
    th, td { padding: 4px 7px; border: 1px solid #35284f; text-align: left; }
    th { background: #271d3a; color: #f3effb; }
    .wk-num { text-align: center; }
    .destaque { color: #f5c542; font-weight: 700; }
    .wk-sub { display: block; color: #a698c2; font-size: 11px; }
    .wk-nota { margin: 0 0 11px; padding: 8px 10px; background: #1d152b; border-left: 3px solid #9333ea; border-radius: 4px; }
    .wk-nota.aviso { border-color: #ef4444; }
    .wk-nota.dica { border-color: #22c55e; }
    .wk-pas { margin-bottom: 5px; background: #1d152b; border: 1px solid #433263; border-radius: 6px; }
    .wk-pas > summary { display: flex; flex-wrap: wrap; gap: 0 8px; padding: 7px 10px; cursor: pointer; }
    .wk-pas > summary::before { content: "▸"; }
    .wk-pas[open] > summary::before { content: "▾"; }
    .wk-pas-corpo { padding: 2px 12px 9px 28px; margin: 0; }
    .wk-rolar, .wk-rolagem { overflow-x: auto; margin-bottom: 11px; }
    .wk-larga { display: block; overflow-x: auto; }
    .wk-tipos { width: auto; font-size: 11px; }
    .wk-tipos th, .wk-tipos td { padding: 2px 3px; text-align: center; min-width: 22px; }
    .wk-tipos .wk-col { writing-mode: vertical-rl; transform: rotate(180deg); }
    .wk-tipos .wk-lin { position: sticky; left: 0; text-align: right; }
    .wk-ef.b { background: #2f6b3c; }
    .wk-ef.m { background: #6b2f2f; }
    .wk-ef.z { background: #000; }
  `;
  const main = el("main");
  const search = el("input", { type: "search", placeholder: "Buscar na Wiki: evolução, passivas, XP…", autocomplete: "off", spellcheck: false });
  const back = el("button", { textContent: "☰ Capítulos", hidden: true });
  document.documentElement.lang = "pt-BR";
  document.title = "Wiki";
  document.head.replaceChildren(el("style", { textContent: CSS }));
  document.body.replaceChildren(el("header", {}, back, search), main);
  main.textContent = "Abrindo a Wiki…";

  let wiki;
  try {
    // Endereço completo: o WebKitGTK não resolve o relativo em um script colocado pelo app.
    wiki = await import(`${location.origin}/pokepedia.mjs`);
    if (!wiki.CAPITULOS?.length) throw new Error("sem capítulos");
  } catch (e) {
    console.error(e);
    document.title = `Wiki não abriu: ${e.message ?? e}`;
    const retry = el("button", { textContent: "Tentar de novo" });
    retry.onclick = () => location.reload();
    main.replaceChildren(el("p", { textContent: "Não deu para abrir a Wiki. Veja se a internet está funcionando. Se o jogo abrir e ela não, use o menu Wiki dentro do jogo." }), retry);
    return;
  }

  // O servidor do jogo manda alguns números só depois do login. O que falta vira "?", nunca um valor inventado.
  const known = {
    maxEquipe: 5,
    multShinyStats: 3,
    tabelaTipos: TIPOS,
    potencias: POTENCIAS.map((mult, i) => ({ n: i + 1, chance: NaN, bonus: mult - 1 })),
    bicicletas: { raridades: ["comum", "incomum", "rara", "mitica", "lendaria"].map((id) => ({ id, velocidade: NaN, peso: NaN })) },
  };
  // Nomes e Speed das espécies: é com eles que a Wiki lista quem tem cada passiva.
  const lists = await Promise.all(["creatures", "creatures-novos", "creatures-outland-novos", "creatures-formas"].map((name) =>
    fetch(`/assets/${name}.json`).then((r) => r.json()).then((d) => d.creatures ?? []).catch(() => null)));
  if (lists.every(Boolean)) known.especies = new Map(lists.flat().map((c) => [c.pokeId, c]));

  // Sem estes, o jogo tira o trecho do capítulo sem deixar sinal.
  const SILENT = ["bossesJogaveis", "catalogoBolas", "especies", "itens", "lojaProdutos", "misticoPool", "ovoShiny", "safariPool", "shinyLooks"];

  const render = (id) => {
    const missed = new Set();
    const data = new Proxy(known, { get: (o, k) => { if (!(k in o)) missed.add(k); return o[k]; } });
    const article = el("article");
    article.innerHTML = wiki.corpoDoCapitulo(id, "pt", data);
    let incomplete = SILENT.some((k) => missed.has(k));
    for (let n, walk = document.createTreeWalker(article, NodeFilter.SHOW_TEXT); (n = walk.nextNode());) {
      let text = n.data.replace(/\+?\b(NaN|undefined)\b%?/g, "?");
      if (missed.has("shinyLooks")) text = text.replace(/^0(?= espécies$|$)/, "?");
      if (text !== n.data) { n.data = text; incomplete = true; }
    }
    for (const table of article.querySelectorAll("table")) {
      const cells = [...table.querySelectorAll("td")];
      const values = cells.filter((td) => td.cellIndex > 0);
      if (!cells.length || (values.length && values.every((td) => ["?", "—"].includes(td.textContent.trim())))) {
        table.replaceWith(el("p", { className: "wk-nota", textContent: "Esta tabela só aparece na Wiki de dentro do jogo." }));
        incomplete = true;
      }
    }
    for (const a of article.querySelectorAll("a")) {
      a.removeAttribute("target");
      if (a.dataset.cap) a.onclick = (e) => { e.preventDefault(); openChapter(a.dataset.cap); };
    }
    if (incomplete) {
      article.prepend(el("p", { className: "faltam", textContent: "Alguns números e tabelas deste capítulo o jogo só mostra para quem está logado, e aqui eles faltam ou aparecem como “?”. Para ver tudo, abra o menu Wiki dentro do jogo." }));
    }
    return article;
  };

  // Troca letra por letra, para a posição no texto sem acento ser a mesma do texto original.
  const plain = (s) => [...s].map((c) => c.normalize("NFD")[0].toLowerCase()).join("");
  const blocksOf = (article) => [...article.querySelectorAll("h4, p:not(.faltam), li, tr, pre, summary, .wk-nota")].filter((b) => !b.querySelector("p, li, tr"));
  const blockText = (b) => (b.tagName === "TR" ? [...b.children].map((c) => c.textContent.trim()).filter(Boolean).join(" · ") : b.textContent).replace(/\s+/g, " ").trim();

  let index;
  const buildIndex = () => wiki.CAPITULOS.map(({ id }) => {
    const title = wiki.tituloDoCapitulo(id, "pt");
    const blocks = blocksOf(render(id)).map((b) => {
      const text = blockText(b);
      return { text, plain: plain(text), heading: b.tagName === "H4" || b.tagName === "SUMMARY" };
    });
    return { id, title, plain: plain(title), blocks };
  });

  const find = (words) => {
    index ??= buildIndex();
    return index.map((c) => {
      const inTitle = words.every((w) => c.plain.includes(w));
      const hits = [];
      c.blocks.forEach((b, i) => {
        if (words.every((w) => b.plain.includes(w) || c.plain.includes(w)) && words.some((w) => b.plain.includes(w))) hits.push(i);
      });
      const headings = hits.filter((i) => c.blocks[i].heading).length;
      return { ...c, hits, score: (inTitle ? 1000 : 0) + headings * 20 + hits.length };
    }).filter((c) => c.score > 0).sort((a, b) => b.score - a.score);
  };

  const snippet = ({ text, plain: flat }, words) => {
    const at = Math.min(...words.map((w) => flat.indexOf(w)).filter((i) => i >= 0));
    const from = at > 50 ? text.lastIndexOf(" ", at - 40) + 1 : 0;
    const word = words.find((w) => flat.startsWith(w, at));
    return el("span", {}, (from ? "…" : "") + text.slice(from, at), el("mark", { textContent: text.slice(at, at + word.length) }),
      text.slice(at + word.length, from + 150) + (text.length > from + 150 ? "…" : ""));
  };

  const showResults = () => {
    const query = search.value.trim();
    if (query.length < 2) return showChapters();
    back.hidden = false;
    let words = plain(query).split(/\s+/);
    let found = find(words);
    // Sem resultado, encurta as palavras aos poucos: "votação" encontra "votos".
    while (!found.length && words.some((w) => w.length > 3)) {
      words = words.map((w) => (w.length > 3 ? w.slice(0, -1) : w));
      found = find(words);
    }
    main.replaceChildren(...found.map((c) => {
      const best = c.hits.find((i) => c.blocks[i].heading) ?? c.hits[0];
      const item = el("button", { className: "resultado" }, el("b", { textContent: c.title }));
      if (best !== undefined) item.append(snippet(c.blocks[best], words));
      item.onclick = () => openChapter(c.id, best);
      return item;
    }));
    if (!found.length) main.textContent = `Nada na Wiki com “${query}”. Tente uma palavra só.`;
    scrollTo(0, 0);
  };

  const showChapters = () => {
    back.hidden = true;
    const nodes = [];
    let group, list;
    for (const c of wiki.CAPITULOS) {
      if (c.grupo !== group) {
        group = c.grupo;
        list = el("div", { className: "lista" });
        nodes.push(el("div", { className: "grupo", textContent: wiki.tituloDoGrupo(group, "pt") }), list);
      }
      const item = el("button", { textContent: wiki.tituloDoCapitulo(c.id, "pt") });
      item.onclick = () => openChapter(c.id);
      list.append(item);
    }
    main.replaceChildren(...nodes);
    scrollTo(0, 0);
  };

  function openChapter(id, block) {
    back.hidden = false;
    const article = render(id);
    const target = block === undefined ? null : blocksOf(article)[block];
    article.prepend(el("h2", { textContent: wiki.tituloDoCapitulo(id, "pt") }));
    main.replaceChildren(article);
    scrollTo(0, 0);
    if (!target) return;
    target.classList.add("achado");
    const closed = target.closest("details");
    if (closed) closed.open = true;
    target.scrollIntoView({ block: "center" });
  }

  let timer;
  search.oninput = () => { clearTimeout(timer); timer = setTimeout(showResults, 150); };
  back.onclick = () => { search.value = ""; showChapters(); };
  showChapters();
  search.focus();
})();
