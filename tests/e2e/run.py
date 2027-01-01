#!/usr/bin/env python3
"""Teste de regressão com o app de verdade, no Windows e no Linux.

Compila uma cópia de teste (identificador, dados e interface separados), abre quatro contas numa
página local que imita o HUD e confere o que cada conta desenhou em cada fase.

    python3 tests/e2e/run.py            compila e testa
    python3 tests/e2e/run.py --rapido   usa a última cópia compilada
"""
import csv
import http.server
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path
from urllib.parse import parse_qs, urlparse

AQUI = Path(__file__).resolve().parent
RAIZ = AQUI.parent.parent
TAURI = RAIZ / "src-tauri"
SAIDA = TAURI / "target" / "e2e"
WINDOWS = os.name == "nt"
APP = SAIDA / ("app-teste.exe" if WINDOWS else "app-teste")
LIMITE_S = 260
SEM_AVANCO_S = 45
# A primeira abertura do motor web em uma máquina recém-criada pode passar de 45 s.
ABERTURA_S = 120
DIAGNOSTICO = SAIDA / "diagnostico"
WEBHOOK = "http://127.0.0.1:9/webhook-antigo"

sinais, conflito = [], threading.Event()
# Recados das janelas que as contas abriram, e as contas que já receberam a ordem de abri-las.
popups, abrir_popups, mandadas = [], threading.Event(), set()
travar, travadas = threading.Event(), []


class Pagina(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        url = urlparse(self.path)
        corpo = (AQUI / "pagina.html").read_bytes()
        if url.path == "/sinal":
            q = {k: v[0] for k, v in parse_qs(url.query).items()}
            sinais.append((time.time() * 1000, q["conta"], int(q["quadros"]), int(q["batidas"]), q["estado"], q["reduz"], int(q["limite"])))
            corpo = b"conflito" if conflito.is_set() and q["conta"] == "2" else b"ok"
            if abrir_popups.is_set() and q["conta"] not in mandadas and q["conta"] == str(len(mandadas) + 1) and len(mandadas) < 3 \
                    and all(any(p["conta"] == c and p["tipo"] in ("chat", "chat-bloqueado") for p in popups) for c in mandadas):
                mandadas.add(q["conta"])
                corpo = b"popups"
            if travar.is_set() and q["conta"] == "3" and not travadas:
                travadas.append(time.time() * 1000)
                corpo = b"trave"
        elif url.path in ("/aba", "/login", "/rajada"):
            corpo = (AQUI / "popup.html").read_bytes()
        self.responde(corpo)

    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length") or 0))
        q = {k: v[0] for k, v in parse_qs(urlparse(self.path).query).items()}
        popups.append({"conta": q["conta"], **json.loads(q["dados"])})
        self.responde(b"ok")

    def responde(self, corpo):
        try:
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(corpo)))
            self.end_headers()
            self.wfile.write(corpo)
        except OSError:
            pass


def compila():
    ui = SAIDA / "ui"
    shutil.rmtree(ui, ignore_errors=True)
    shutil.copytree(RAIZ / "ui", ui)
    shutil.copy(AQUI / "roteiro.js", ui)
    html = (ui / "index.html").read_text("utf-8")
    alvo = '<script src="app.js"></script>'
    assert html.count(alvo) == 1, "index.html mudou: atualize onde o roteiro entra"
    (ui / "index.html").write_text(html.replace(alvo, alvo + '<script src="roteiro.js"></script>'), "utf-8")
    config = {
        "identifier": "io.pokeidle.multideck.e2e",
        # Relativo de propósito: o Tauri confunde "D:\\..." com um endereço de internet.
        "build": {"frontendDist": ui.relative_to(TAURI).as_posix()},
        "app": {"security": {"capabilities": ["default", {
            "identifier": "e2e", "windows": ["main"], "webviews": ["shell"],
            "permissions": ["core:window:allow-close", "core:window:allow-minimize", "core:window:allow-unminimize"],
        }]}},
    }
    env = {**os.environ, "TAURI_CONFIG": json.dumps(config)}
    subprocess.run(["cargo", "build"], cwd=TAURI, env=env, check=True)
    shutil.copy(TAURI / "target" / "debug" / ("pokeidle-multideck.exe" if WINDOWS else "pokeidle-multideck"), APP)
    # Sem isto, o próximo `cargo build` normal reaproveitaria a cópia de teste.
    os.utime(TAURI / "tauri.conf.json")


def diagnostica(pid):
    """Guarda o que ajuda a entender um app parado, já que no GitHub não dá para olhar a tela."""
    shutil.rmtree(DIAGNOSTICO, ignore_errors=True)
    DIAGNOSTICO.mkdir(parents=True)
    if not WINDOWS:
        subprocess.run(f"ps -eo pid,ppid,stat,wchan:30,args --forest | tail -60 > '{DIAGNOSTICO}/processos.txt'", shell=True)
        return
    ps = f"""
    Get-Process -Id {pid} | Format-List Id,Responding,MainWindowTitle,CPU | Out-File '{DIAGNOSTICO}\\app.txt'
    Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' OR ProcessId={pid}" |
      Format-List ProcessId,ParentProcessId,CommandLine | Out-File -Width 4000 '{DIAGNOSTICO}\\processos.txt'
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $r = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $b = New-Object System.Drawing.Bitmap $r.Width, $r.Height
    [System.Drawing.Graphics]::FromImage($b).CopyFromScreen($r.Location, [System.Drawing.Point]::Empty, $r.Size)
    $b.Save('{DIAGNOSTICO}\\tela.png')
    """
    subprocess.run(["powershell", "-NoProfile", "-Command", ps], timeout=60)
    cdb = Path(r"C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe")
    if cdb.exists():
        with open(DIAGNOSTICO / "pilhas.txt", "wb") as f:
            subprocess.run([str(cdb), "-pv", "-p", str(pid), "-c", "~*kc 60; qd"], stdout=f, stderr=f, stdin=subprocess.DEVNULL, timeout=90)
        # A pilha da thread da janela mostra onde o app parou.
        texto = (DIAGNOSTICO / "pilhas.txt").read_text("utf-8", "replace")
        print("\n".join(texto[max(texto.find("   0  Id:"), 0):].splitlines()[:70]), flush=True)
        print("recados das janelas:", popups, flush=True)


def processos_de_pagina(pid):
    """Quantos processos desenham páginas: um da interface e um que as contas dividem."""
    if WINDOWS:
        ps = ("Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | "
              "Where-Object { $_.CommandLine -match '--type=renderer' -and $_.CommandLine -match 'dados-" + str(os.getpid()) + "' } | "
              "Measure-Object | ForEach-Object Count")
        return int(subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True, text=True).stdout.strip() or 0)
    linhas = subprocess.run(["ps", "-eo", "pid=,ppid=,comm="], capture_output=True, text=True).stdout.splitlines()
    pais = {int(p): (int(pp), nome) for p, pp, nome in (x.split(None, 2) for x in linhas)}

    def do_app(p):
        while p in pais:
            if p == pid:
                return True
            p = pais[p][0]
        return False
    return sum(nome.startswith("WebKitWebProces") and do_app(p) for p, (_, nome) in pais.items())


def escuta_avisos():
    """No Linux, guarda os avisos que o app manda ao sistema, mesmo sem ninguém para mostrá-los."""
    if WINDOWS or not shutil.which("dbus-monitor"):
        return None
    arquivo = open(SAIDA / "avisos.txt", "w+b")
    filtro = "interface='org.freedesktop.Notifications',member='Notify'"
    return subprocess.Popen(["dbus-monitor", "--session", filtro], stdout=arquivo, stderr=subprocess.DEVNULL), arquivo


def avisos_do_sistema(escuta):
    if WINDOWS:
        ps = ("[void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime];"
              "[Console]::OutputEncoding = [Text.Encoding]::UTF8;"
              "[Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory('PokeIdle MultiDeck') | ForEach-Object { $_.Content.GetXml() }")
        r = subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True, timeout=30)
        return (r.stdout + r.stderr).decode("utf-8", "replace")
    if not escuta:
        return None
    monitor, arquivo = escuta
    monitor.terminate()
    monitor.wait()
    arquivo.seek(0)
    return arquivo.read().decode("utf-8", "replace")


def memoria_privada_mb(pid):
    """O que o contador do próprio Windows diz do app e dos processos que ele abriu."""
    ps = ("$m = @{}; Get-CimInstance Win32_PerfRawData_PerfProc_Process | ForEach-Object { $m[[int]$_.IDProcess] = $_.WorkingSetPrivate }; "
          "Get-CimInstance Win32_Process | ForEach-Object { \"$($_.ProcessId) $($_.ParentProcessId) $([int64]$m[[int]$_.ProcessId])\" }")
    linhas = subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True, text=True).stdout.splitlines()
    processos = [tuple(map(int, x.split())) for x in linhas if len(x.split()) == 3]
    do_app = {pid}
    while novos := {p for p, pai, _ in processos if pai in do_app} - do_app:
        do_app |= novos
    return sum(m for p, _, m in processos if p in do_app) / 1024 ** 2


def reabre(app, arquivo, env):
    """Encerra o app à força, abre de novo e devolve o que ele religou sozinho."""
    app.kill()
    app.wait()
    time.sleep(2)
    cfg = json.loads(arquivo.read_text("utf-8"))
    cfg["nicknames"][1], cfg["nicknames"][3] = "reabrir", ""
    arquivo.write_text(json.dumps(cfg), "utf-8")
    resposta = {"sessao": json.loads((arquivo.parent / "session.json").read_text("utf-8"))}
    novo = subprocess.Popen([str(APP)], env=env)
    try:
        limite = time.time() + 40
        while time.time() < limite and novo.poll() is None and "reabertas" not in resposta:
            time.sleep(0.3)
            try:
                resposta.update(json.loads(json.loads(arquivo.read_text("utf-8"))["nicknames"][3] or "{}"))
            except (OSError, ValueError):
                pass
    finally:
        if novo.poll() is None:
            novo.kill()
            novo.wait()
    return resposta


def roda():
    servidor = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Pagina)
    threading.Thread(target=servidor.serve_forever, daemon=True).start()
    # No Windows, o motor web ainda segura arquivos no fim da rodada e parte da pasta sobra. O cache do
    # CI guarda a sobra, e o número do processo pode se repetir.
    for sobra in SAIDA.glob("dados-*"):
        shutil.rmtree(sobra, ignore_errors=True)
    dados = SAIDA / f"dados-{os.getpid()}"
    pasta = dados / ("PokeIdleMulti" if WINDOWS else "pokeidle-multideck")
    pasta.mkdir(parents=True)
    arquivo = pasta / "config.json"
    # De propósito, um arquivo de versão antiga: sem as opções novas.
    arquivo.write_text(json.dumps({
        "minimize_to_tray": True, "poll_seconds": 5, "start_muted": True, "desktop_notifications": True,
        "discord_webhook_url": WEBHOOK, "nicknames": ["Principal", "", "", ""],
    }), "utf-8")
    # A conta 3 já caçou 5 horas em cada uma de duas hunts hoje. O dia seguinte também entra porque o
    # dia do jogo pode virar no meio do teste.
    hoje = (int(time.time()) + 3 * 3600) // 86400
    def medida(dia, hunt, nivel, abates):
        hordas, ritmo = abates // 16, 18000 / abates
        return {"trainer": "treinador_tres", "pokemon": "Tyranitar", "day": dia, "hunt": hunt, "level": nivel, "secs": 18000.0,
                "base_xp": abates * 30000.0, "coins": 0, "kills": abates, "exits": 0, "hordes": hordas,
                "pace": ritmo * hordas, "pace_squared": ritmo * ritmo * hordas,
                "recent": [{"secs": 300.0, "kills": abates // 60, "level_sum": 350.0 * (abates // 60), "level_kills": abates // 60}] * 12}
    (pasta / "hunts.json").write_text(json.dumps({"bonus": {}, "records": [
        medida(dia, *hunt) for dia in (hoje, hoje + 1) for hunt in (("Larvitar", 290, 2400), ("Pupitar", 300, 3600))
    ]}), "utf-8")
    # Como fica depois de atualizar da 0.1.4, que tinha um perfil por conta.
    (pasta / "profiles" / "slot-1").mkdir(parents=True)
    env = {**os.environ, ("APPDATA" if WINDOWS else "XDG_DATA_HOME"): str(dados),
           "MULTIDECK_GAME_URL": f"http://127.0.0.1:{servidor.server_port}/"}
    escuta = escuta_avisos()
    app = subprocess.Popen([str(APP)], env=env)
    diario, diario_extra, reaberto, segunda, comeco = {}, {}, False, None, time.time()
    passo, avanco = None, comeco
    try:
        while time.time() - comeco < LIMITE_S and app.poll() is None and not diario.get("fim"):
            time.sleep(0.3)
            try:
                diario = json.loads(json.loads(arquivo.read_text("utf-8"))["nicknames"][3] or "{}")
            except (OSError, ValueError):
                pass  # o app estava gravando
            if diario.get("passo") != passo:
                if passo is None:
                    print(f"o app levou {time.time() - comeco:.0f} s para abrir", flush=True)
                    comeco = time.time()
                passo, avanco = diario.get("passo"), time.time()
            elif time.time() - avanco > (ABERTURA_S if passo is None else SEM_AVANCO_S):
                break
            if "quatro_na_tela" in diario.get("fases", {}):
                conflito.set()
                if "paginas" not in diario_extra:
                    diario_extra["paginas"] = processos_de_pagina(app.pid)
                    if WINDOWS:
                        diario_extra["avisos"] = avisos_do_sistema(None)
                        diario_extra["memoria"] = (diario["sistema"]["appRamMb"], memoria_privada_mb(app.pid))
            if diario.get("passo") == "popups":
                abrir_popups.set()
            if str(diario.get("passo")).startswith("conta travada"):
                travar.set()
            if "na_bandeja" in diario.get("fases", {}) and not reaberto:
                reaberto = True
                segunda = subprocess.Popen([str(APP)], env=env)
        diario["app_vivo"] = app.poll() is None
        if not diario["app_vivo"]:
            print(f"o app fechou sozinho, código {app.returncode}, em: {passo}", flush=True)
        diario.update(diario_extra)
        diario["reaberto"] = reabre(app, arquivo, env) if diario.get("fim") else {}
        diario["segunda_copia_fechou"] = segunda is not None and segunda.wait(10) == 0
    except subprocess.TimeoutExpired:
        diario["segunda_copia_fechou"] = False
    finally:
        if app.poll() is None and (not diario.get("fim") or diario.get("erros")):
            print(f"parou em: {passo or 'antes de o roteiro começar'}", flush=True)
            try:
                diagnostica(app.pid)
            except (OSError, subprocess.SubprocessError) as e:
                print(f"diagnóstico incompleto: {e}")
        for p in (segunda, app):
            if p and p.poll() is None:
                p.kill()
                p.wait()
        if escuta:
            diario["avisos"] = avisos_do_sistema(escuta)
        shutil.rmtree(dados, ignore_errors=True)
    return diario


def le_registro(aviso, bruto=False):
    """O arquivo salvo tem duas tabelas: a do aplicativo e, depois de uma linha em branco, a do HxH."""
    salvo = Path(aviso.partition(": ")[2])
    if not aviso.startswith("Salvo com") or not salvo.is_file():
        return ("", []) if bruto else ([], [])
    texto = salvo.read_text("utf-8-sig")
    salvo.unlink()
    tabelas = [list(csv.DictReader(t.splitlines(), delimiter=";")) for t in texto.split("\n\n")]
    return (texto, tabelas[0]) if bruto else (tabelas + [[]])[:2]


def confere(d):
    falhas = []

    def ok(nome, passou, detalhe=""):
        print(f"  {'ok   ' if passou else 'FALHA'} {nome}{'  ' + str(detalhe) if detalhe != '' else ''}")
        if not passou:
            falhas.append(nome)

    def ritmo(fase, conta):
        inicio, fim = d["fases"][fase]
        z = [s for s in sinais if s[1] == str(conta) and inicio <= s[0] <= fim]
        if len(z) < 2:
            return None
        t = (z[-1][0] - z[0][0]) / 1000
        return (z[-1][2] - z[0][2]) / t, (z[-1][3] - z[0][3]) / t

    ok("roteiro chegou ao fim sem erro", bool(d.get("fim")) and not d.get("erros"), d.get("erros") or "")
    ok("app continuou aberto", d.get("app_vivo") is True)
    ok("configuração de versão antiga foi mantida", d.get("webhook") == WEBHOOK and d.get("apelido1") == "Principal")
    ok("abrir de novo não cria segunda cópia", d.get("segunda_copia_fechou") is True)

    for conta in "1234":
        z = [s for s in sinais if s[1] == conta]
        visivel = next((s[0] for s in z if s[4] == "visible"), None)
        desenhou = next((s[0] for s in z if s[2] > 1), None)
        if visivel is not None:
            demora = "nunca desenhou" if desenhou is None else f"desenhou {max(0, desenhou - visivel) / 1000:.1f} s depois de aparecer"
            print(f"        conta {conta}: {demora}")

    wayland = not WINDOWS and os.environ.get("GDK_BACKEND") != "x11" and bool(os.environ.get("WAYLAND_DISPLAY"))
    na_tela = {
        "so_conta_1": [1], "so_conta_3": [3], "quatro_na_tela": [1, 2, 3, 4], "configuracoes_abertas": [],
        "na_bandeja": [], "voltou_da_bandeja": [1], "minimizada": [], "restaurada": [1], "conta_2_desligada": [1], "depois_de_travar": [1],
    }
    for fase, visiveis in na_tela.items():
        if fase not in d.get("fases", {}):
            ok(fase, False, "não aconteceu")
            continue
        if fase == "minimizada" and wayland:
            print("  pulou minimizada  (o Wayland não informa isso ao app)")
            continue
        r = {c: ritmo(fase, c) for c in (1, 2, 3, 4)}
        ligadas = [1, 3, 4] if fase in ("conta_2_desligada", "depois_de_travar") else [1, 2, 3, 4]
        desenha = all(r[c] and r[c][0] > 1 for c in visiveis)
        parada = all(r[c] and r[c][0] < 0.5 for c in ligadas if c not in visiveis)
        # 10 batidas por segundo é o normal; a economia do navegador derrubaria para 1 ou menos.
        ativa = all(r[c] and r[c][1] > 6 for c in ligadas)
        resumo = " ".join(f"c{c}={'--' if not r[c] else f'{r[c][0]:.0f}q/{r[c][1]:.0f}t'}" for c in r)
        ok(f"{fase}: só a conta na tela desenha", desenha and parada, resumo)
        ok(f"{fase}: contas ligadas seguem ativas", ativa)
    if "conta_2_desligada" in d.get("fases", {}):
        ok("conta desligada parou de vez", ritmo("conta_2_desligada", 2) is None)

    r = d.get("reaberto") or {}
    ok("reabrir religa só as contas que estavam ligadas", r.get("reabertas") == [1, 3, 4] and r.get("foco") == 1, r.get("reabertas"))
    ok("o app lembra quais contas caçavam", [a["hunting"] for a in r.get("sessao", {}).get("accounts", [])] == [True, False, True, True])

    c1 = (d.get("contas") or [{}])[0]
    lido = {k: c1.get(k) for k in ("treinador", "nivel", "xp", "bolas", "pocoes", "revives")}
    esperado = {"treinador": "treinador_teste", "nivel": "407", "xp": 69873525, "bolas": 48, "pocoes": 22, "revives": 44}
    ok("leitura do HUD", lido == esperado, "" if lido == esperado else lido)
    hunts = d.get("hunts") or [{}]
    h = hunts[0]
    ok("rendimento medido por hunt", len(hunts) == 1 and (h.get("hunt"), h.get("level"), h.get("pokemon")) == ("Larvitar", 290, "Tyranitar")
       and abs(h["xp_per_hour"] / 360e6 - 1) < 0.1 and abs(h["coins_per_hour"] / -360e3 - 1) < 0.1, hunts)
    hxh = d.get("hxh") or {}
    tela = hxh.get("conta1", "")
    ok("HxH mostra a hunt medida ao lado do previsto", hxh.get("aberto") and "Larvitar Nv 290 · você está aqui" in tela and re.search(r"Real, último", tela) and "medido ±" in tela, repr(tela))
    ok("o i do HxH mostra a conta com os números", re.search(r"\d × [\d.]+ × 4,48 = [\d.]+M XP/h", hxh.get("explica", "")), repr(hxh.get("explica")))
    aviso = d.get("registro") or ""
    linhas = le_registro(aviso)[1]
    final = d.get("registroFinal") or ""
    bruto, app = le_registro(final, bruto=True)
    da_1 = [x for x in linhas if x["conta"] == "1"]
    ok("o registro sai em Downloads, com previsto e real", bool(da_1) and all(x["hunt"] == "Larvitar" and x["pokemon"] == "Tyranitar"
       and float(x["formula_xp_h"]) > 0 and float(x["chegada_xp_h"]) > 0 and abs(float(x["real_xp_h"]) / 360e6 - 1) < 0.1 for x in da_1), (aviso, da_1))
    da_2 = [x for x in linhas if x["conta"] == "2"]
    ok("o registro compara cada abate e o cartão com as fórmulas", bool(da_2) and all(x["pokemon"] == "Blastoise" and x["hp_cheio_real"] == "40000"
       and abs(float(x["xp_abate_treinador_real"]) / float(x["xp_abate_treinador_formula"]) - 1) < 0.01 and x["ouro_abate_real"] == x["ouro_abate_formula"]
       and abs(float(x["segundos_abate_real_mediana"].replace(",", ".")) - 4) < 0.6 for x in da_2), da_2)
    ok("os IVs e o refino de cada atributo vêm da ficha do Pokemon", bool(da_2) and all((x["iv_por_atributo"], x["refino_por_atributo"]) ==
       ("27 27 27 27 27 27", "0 0 0 3 0 0") for x in da_2), da_2)
    ok("o registro não leva nick nem apelido", bool(linhas) and not any(n in str(linhas) for n in ("treinador_teste", "treinador_dois", "Casco")))
    def tem(tipo, o_que, conta="", detalhe=""):
        return [x for x in app if x["tipo"] == tipo and o_que in x["o_que"] and x["conta"] == conta and detalhe in x["detalhe"]]
    ok("o registro do aplicativo tem hora, fuso, versão e sistema em toda linha", bool(app) and all(
        re.fullmatch(r"\d{4}-\d\d-\d\d \d\d:\d\d:\d\d", x["quando"]) and re.fullmatch(r"UTC[+-]\d\d:\d\d", x["fuso"])
        and x["versao"] and x["sistema"] == ("windows" if WINDOWS else "linux") and bool(x["inicio"]) == bool(x["segundos"]) for x in app), app[:3])
    ok("o registro mostra a abertura e o computador", bool(tem("app", "abriu") and tem("app", "computador")), tem("app", ""))
    parou = tem("conta", "", "3", "antes: sem responder")
    ok("o registro mostra a conta travada e quanto demorou a voltar", bool(tem("conta", "sem responder", "3")) and any("Auto-Reload" in x["o_que"] for x in app)
       and any(int(x["segundos"]) > 40 for x in parou), [x for x in app if x["conta"] == "3"])
    ok("o registro mostra a conta aberta em outro lugar e a desligada", bool(tem("conta", "aberta em outro lugar", "2") and tem("conta", "desligada", "2")))
    ok("o registro guarda o erro da interface e o do Discord sem os segredos", bool(tem("falha", "interface: script", detalhe="erro de teste em [link]") and tem("falha", "Discord")), tem("falha", ""))
    ok("um emoji cortado no meio não estraga a leitura", bool(app) and not [x for x in app if x["o_que"] == "entender a página"], tem("falha", "", "4"))
    if WINDOWS:
        ok("o nome do Windows sai com os acentos certos", bool(tem("app", "computador", detalhe="Windows")) and "\ufffd" not in bruto, tem("app", "computador"))
    uso = tem("consumo", "")
    ok("o registro mede memória e processador", bool(uso) and all(float(x["ram_app_mb"]) > 50 and 0 < float(x["cpu_app_pct"].replace(",", ".")) <= 100
       and 0 < int(x["ram_maior_processo_mb"]) < int(x["ram_app_mb"]) and x["leitura_mais_lenta_ms"] for x in uso), uso)
    vazou = [s for s in ("treinador_teste", "treinador_dois", "treinador_tres", "Casco", "Principal", "segredo", "abc123", "webhook", "http", "127.0.0.1", str(Path.home())) if s in bruto]
    ok("o registro não leva nick, apelido, link nem senha", bool(bruto) and not vazou, vazou)
    cedo = d.get("cedo") or {}
    calculadas = [c["hunt"] for c in (cedo.get("outlook") or {}).get("ranking", [])]
    ok("calcula pelo cartão do Pokemon, sem esperar 3 hordas", "Larvitar" in calculadas and all(x["source"] == "measuring" for x in cedo["hunts"]), cedo)
    sem = (d.get("semSessao") or {}).get("outlook") or {}
    ok("HxH funciona sem o XP/h na tela do jogo", (sem.get("pokemon"), sem.get("pokemon_level"), sem.get("hunt")) == ("Casco", 562, ["Larvitar", 290])
       and "Larvitar" in [c["hunt"] for c in sem["ranking"]] and sem["missing_day_type"] is False, sem)
    ok("conta os abates pelo XP do treinador", 3 <= ((sem.get("check") or {}).get("kills") or 0) < 30, sem.get("check"))
    ok("histórico de hunts continua depois de reabrir", [x["hunt"] for x in r.get("hunts") or []] == ["Larvitar"])
    for conta in "123":
        z = {p["tipo"]: p for p in popups if p["conta"] == conta}
        aba, login, chat = z.get("aba", {}), z.get("login", {}), z.get("chat", {})
        ok(f"conta {conta}: aba nova abre com o login da conta", aba.get("login") == f"conta{conta}" and aba.get("opener") is False, aba)
        ok(f"conta {conta}: pop-up conversa com a página que o abriu", z.get("recado", {}).get("texto") == "login-ok" and login.get("opener") is True, z.get("recado"))
        ok(f"conta {conta}: chat solto abre no tamanho pedido", chat.get("texto") == "chat" and abs(chat.get("largura", 0) - 440) < 20, chat or z.get("chat-bloqueado"))
        ok(f"conta {conta}: o jogo usa a janela comum para o chat", chat.get("pip") is False, chat)
        if conta != "2":
            ok(f"conta {conta}: fechar o chat no X avisa a página", "chat-fechou" in z)
        ok(f"conta {conta}: janelas não alcançam os comandos do app", all(p.get("comando") == "negado" for p in (aba, login)), (aba.get("comando"), login.get("comando")))
        ok(f"conta {conta}: pedidos ao mesmo tempo não travam o app", "rajada" in z)
    j = d.get("janelas") or {}
    ok("páginas que se fecham levam a janela junto", len(j.get("abertas", [])) == 3, j)
    ok("título da janela mostra a conta", sorted(j.get("titulos", [])) == [f"chat-solto · Conta {n}" for n in (1, 2, 3)], j)
    ok("fechar uma janela não fecha as outras", len(j.get("outras", [])) == 1, j)
    ok("desligar a conta fecha o chat solto dela", j.get("sobraram") == [], j)
    alertas = d.get("alertas") or []
    # No WebKitGTK antes do 2.52 o app separa as contas de propósito (veja `sharing_is_stable`).
    antigo = not WINDOWS and subprocess.run(["pkg-config", "--atleast-version=2.52", "webkit2gtk-4.1"]).returncode != 0
    ok("as quatro contas " + ("têm processos separados" if antigo else "dividem um processo"), d.get("paginas") == (5 if antigo else 2),
       f"{d.get('paginas')} processos de página, com a interface")
    novos = [a for a in alertas if a["texto"].startswith("As contas agora")]
    ok("quem vem da 0.1.4 é avisado uma vez para entrar de novo", len(novos) == 1, novos)
    travou = [a for a in alertas if "recarregado: a página não respondia" in a["texto"] and a["nivel"] == "warn"]
    ok("uma conta travada é recarregada uma vez só", len(travadas) == 1 and len(travou) == 1, travou)
    alertas = [a for a in alertas if a not in novos + travou]
    ok("alerta de conta aberta em outro lugar", any(a["conta"] == 2 and a["nivel"] == "err" for a in alertas))
    conselho = "Troque para Pupitar Nv 300"
    tela = hxh.get("conta3", "")
    ok("HxH acompanha a conta em foco e recomenda a hunt que rende mais", conselho in tela and "Conta 3" in tela, repr(tela))
    ok("HxH calcula a hunt vista no Mapa", "Ancient Pupitar Nv 150" in tela and "calculado ±" in tela and "Tyranitar Nv 900" not in tela, repr(tela))
    ok("avisa uma vez que outra hunt rende mais", [conselho in a["texto"] for a in alertas if a["conta"] == 3] == [True])
    votos = [a["conta"] for a in alertas if "já pode votar" in a["texto"]]
    ok("lembra uma vez da votação, só na conta liberada", votos == [4], votos)
    quedas = [a for a in alertas if "1 queda, 1 revive usado" in a["texto"]]
    ok("avisa uma vez a queda que já sumiu da tela", [a["conta"] for a in quedas] == [2], quedas)
    avisos = d.get("avisos")
    if avisos is None:
        print("  pulou avisos do sistema  (falta o dbus-monitor)")
    else:
        ok("captura shiny tem aviso próprio", "SHINY! Conta 2 · treinador_dois capturou Shiny Larvitar" in avisos, "" if "SHINY" in avisos else avisos[-3000:])
        ok("captura comum avisa com os dados do jogo", "Conta 2 · treinador_dois capturou Charizard" in avisos
           and "P2 · IV 162 · Q 1,600 · N 3,704" in avisos)
        ok("captura antiga não vira aviso", "Antigo" not in avisos)
    falsos = [a for a in alertas if a["conta"] not in (2, 3) and "já pode votar" not in a["texto"]]
    ok("nenhum alerta falso nas outras contas", not falsos, falsos or "")
    ok("Wiki abre no painel e fecha ao trocar de painel", d.get("wikiAberta") is True and d.get("wikiFechada") is True)
    ok("páginas recebem 'reduzir movimento'", bool(sinais) and sinais[-1][5] == "true")
    if WINDOWS:
        limite = sinais[-1][6] / 2**20 if sinais else 0
        ok("memória do JavaScript limitada", 0 < limite < 2200, f"{limite:.0f} MB")
    s = d.get("sistema") or {}
    # O executável sozinho usa uns 10 MB; passar muito disso mostra que as contas entraram na soma.
    ok("medidor de RAM soma as contas", s.get("ramTotalGb", 0) > 0 and s.get("appRamMb", 0) > (70 if WINDOWS else 150), f"{s.get('appRamMb', 0):.0f} MB com 3 contas")
    if WINDOWS:
        app_mb, windows_mb = d.get("memoria") or (0, 0)
        ok("medidor de RAM bate com o contador do Windows", windows_mb > 0 and abs(app_mb - windows_mb) < 0.25 * windows_mb,
           f"app {app_mb:.0f} MB, Windows {windows_mb:.0f} MB")
    return falhas


def tela_bloqueada():
    """No Wayland, com a tela bloqueada, nenhum programa desenha e o teste reprovaria à toa."""
    if WINDOWS or os.environ.get("GDK_BACKEND") == "x11" or not os.environ.get("WAYLAND_DISPLAY"):
        return False
    alvo = ["--dest", "org.freedesktop.ScreenSaver", "--object-path", "/ScreenSaver", "--method", "org.freedesktop.ScreenSaver.GetActive"]
    try:
        r = subprocess.run(["gdbus", "call", "--session", *alvo], capture_output=True, text=True, timeout=5)
    except (OSError, subprocess.TimeoutExpired):
        return False
    return "true" in r.stdout


if __name__ == "__main__":
    if tela_bloqueada():
        sys.exit("NÃO TESTADO: a tela está bloqueada. Desbloqueie e rode de novo.")
    if "--rapido" not in sys.argv:
        compila()
    resultado = roda()
    problemas = confere(resultado)
    print(f"\n{'REPROVADO: ' + ', '.join(problemas) if problemas else 'APROVADO'}")
    sys.exit(1 if problemas else 0)
