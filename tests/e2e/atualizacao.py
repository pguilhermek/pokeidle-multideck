#!/usr/bin/env python3
"""Teste da atualização com instaladores de verdade, no Windows e no Linux.

Gera as versões 0.0.1 e 0.0.2, instala a primeira e deixa o app se atualizar por um servidor local.
Instala por cima do app da máquina, então só roda no GitHub (ou com CI=true, por sua conta).
"""
import http.server
import json
import os
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path
from urllib.parse import parse_qs, unquote, urlparse

AQUI = Path(__file__).resolve().parent
RAIZ = AQUI.parent.parent
TAURI = RAIZ / "src-tauri"
SAIDA = TAURI / "target" / "atualizacao"
WINDOWS = os.name == "nt"
PASTA_APP = Path(os.environ.get("LOCALAPPDATA", "")) / "PokeIdle MultiDeck"
PORTA = 8765
batidas = []


class Servidor(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        url = urlparse(self.path)
        arquivo = SAIDA / "servidor" / unquote(url.path).lstrip("/")
        if url.path == "/sinal":
            batidas.append((time.time(), parse_qs(url.query)["conta"][0]))
            corpo = b"ok"
        else:
            corpo = arquivo.read_bytes() if arquivo.is_file() else (AQUI / "pagina.html").read_bytes()
        try:
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(corpo)))
            self.end_headers()
            self.wfile.write(corpo)
        except OSError:
            pass


def tauri(*args, env=None):
    subprocess.run([shutil.which("npx"), "--yes", "@tauri-apps/cli@2", *map(str, args)], cwd=RAIZ, env=env, check=True)


def compila():
    """Devolve o instalador da 0.0.1 e deixa a 0.0.2, assinada, no servidor local."""
    shutil.rmtree(SAIDA, ignore_errors=True)
    ui = SAIDA / "ui"
    shutil.copytree(RAIZ / "ui", ui)
    shutil.copy(AQUI / "roteiro_atualizacao.js", ui)
    html = (ui / "index.html").read_text("utf-8")
    alvo = '<script src="app.js"></script>'
    assert html.count(alvo) == 1, "index.html mudou: atualize onde o roteiro entra"
    (ui / "index.html").write_text(html.replace(alvo, alvo + '<script src="roteiro_atualizacao.js"></script>'), "utf-8")

    chave = SAIDA / "teste.key"
    tauri("signer", "generate", "--ci", "-f", "-p", "teste", "-w", chave)
    env = {**os.environ, "TAURI_SIGNING_PRIVATE_KEY": chave.read_text(), "TAURI_SIGNING_PRIVATE_KEY_PASSWORD": "teste"}
    pacotes = {}
    for versao in ("0.0.1", "0.0.2"):
        config = SAIDA / f"{versao}.json"
        config.write_text(json.dumps({
            "version": versao,
            "build": {"frontendDist": ui.relative_to(TAURI).as_posix()},
            "app": {"security": {"capabilities": ["default", {
                "identifier": "e2e", "windows": ["main"], "webviews": ["shell"], "permissions": ["core:window:allow-close"],
            }]}},
            "bundle": {"targets": ["nsis" if WINDOWS else "deb"]},
            "plugins": {"updater": {
                "pubkey": Path(f"{chave}.pub").read_text(),
                "endpoints": [f"http://127.0.0.1:{PORTA}/latest.json"],
                "dangerousInsecureTransportProtocol": True,
            }},
        }), "utf-8")
        tauri("build", "--debug", "--config", TAURI / "tauri.publicar.json", "--config", config, env=env)
        final = "-setup.exe" if WINDOWS else ".deb"
        pacotes[versao] = next(p for p in (TAURI / "target/debug/bundle").rglob(f"*{versao}*{final}"))

    servidor = SAIDA / "servidor"
    servidor.mkdir()
    novo = pacotes["0.0.2"]
    shutil.copy(novo, servidor / "pacote")
    (servidor / "latest.json").write_text(json.dumps({"version": "0.0.2", "notes": "Teste", "platforms": {
        "windows-x86_64-nsis" if WINDOWS else "linux-x86_64-deb": {
            "url": f"http://127.0.0.1:{PORTA}/pacote", "signature": Path(f"{novo}.sig").read_text(),
        },
    }}), "utf-8")
    return pacotes["0.0.1"]


def versao_instalada():
    if WINDOWS:
        import winreg
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall\PokeIdle MultiDeck") as k:
            return winreg.QueryValueEx(k, "DisplayVersion")[0]
    return subprocess.run(["dpkg-query", "-W", "-f", "${Version}", "poke-idle-multi-deck"], capture_output=True, text=True).stdout


def apps_abertos():
    if WINDOWS:
        r = subprocess.run(["tasklist", "/FI", "IMAGENAME eq pokeidle-multideck.exe", "/NH"], capture_output=True, text=True, errors="replace")
        return r.stdout.count("pokeidle-multideck.exe")
    return len(subprocess.run(["pgrep", "-f", "^/usr/bin/pokeidle-multideck"], capture_output=True, text=True).stdout.split())


def encerra():
    if WINDOWS:
        subprocess.run(["taskkill", "/F", "/T", "/IM", "pokeidle-multideck.exe"], capture_output=True)
    else:
        subprocess.run(["pkill", "-9", "-f", "^/usr/bin/pokeidle-multideck"])
    time.sleep(2)


def testa(modo, instalador):
    batidas.clear()
    env = {**os.environ, "MULTIDECK_GAME_URL": f"http://127.0.0.1:{PORTA}/"}
    if WINDOWS:
        # O instalador reabre o app sem as variáveis deste teste, então vale a pasta de verdade.
        pasta = Path(os.environ["APPDATA"]) / "PokeIdleMulti"
        subprocess.run([str(instalador), "/S"], check=True)
        programa = PASTA_APP / "pokeidle-multideck.exe"
    else:
        pasta = SAIDA / f"dados-{modo}" / "pokeidle-multideck"
        senha = SAIDA / "bin" / "pkexec"
        senha.parent.mkdir(exist_ok=True)
        senha.write_text('#!/bin/sh\nexec sudo -n "$@"\n')  # no lugar da janela que pede a senha
        senha.chmod(0o755)
        env.update(XDG_DATA_HOME=str(pasta.parent), PATH=f"{senha.parent}:{env['PATH']}")
        subprocess.run(["sudo", "-n", "dpkg", "-i", str(instalador)], check=True)
        programa = Path("/usr/bin/pokeidle-multideck")
    assert versao_instalada() == "0.0.1"
    shutil.rmtree(pasta, ignore_errors=True)
    pasta.mkdir(parents=True)
    config = pasta / "config.json"
    config.write_text(json.dumps({
        "minimize_to_tray": False, "poll_seconds": 5, "desktop_notifications": False,
        "nicknames": ["Principal", modo, "", ""],
    }), "utf-8")

    app = subprocess.Popen([str(programa)], env=env)
    diario, limite = {}, time.time() + 90
    while time.time() < limite:
        time.sleep(0.3)
        try:
            diario = json.loads(json.loads(config.read_text("utf-8"))["nicknames"][3] or "{}")
        except (OSError, ValueError):
            pass  # o app estava gravando
        if diario.get("versao") == "0.0.2" if modo == "agora" else app.poll() is not None and versao_instalada() == "0.0.2":
            break
    time.sleep(6)  # tempo para as contas reabertas darem sinal, ou para o app reabrir sem dever
    abertos, instalada = apps_abertos(), versao_instalada()
    encerra()

    falhas = []

    def ok(nome, passou, detalhe=""):
        print(f"  {'ok   ' if passou else 'FALHA'} {modo}: {nome}  {detalhe}", flush=True)
        if not passou:
            falhas.append(f"{modo}: {nome}")

    ok("a versão nova foi instalada", instalada == "0.0.2", instalada)
    ok("o app antigo fechou", app.poll() is not None)
    if modo == "agora":
        ok("o app reabriu na versão nova, com as mesmas contas", diario.get("versao") == "0.0.2" and diario.get("contas") == [1, 3], diario)
        for conta in "13":
            z = [t for t, c in batidas if c == conta]
            pausa = max((b - a for a, b in zip(z, z[1:])), default=999)
            ok(f"conta {conta} voltou em menos de 60 s", pausa < 60 and time.time() - z[-1] < 20, f"pausa de {pausa:.1f} s")
    else:
        ok("o app ficou fechado", abertos == 0, abertos)
        abertas = json.loads((pasta / "session.json").read_text("utf-8"))["accounts"]
        ok("as contas ficaram anotadas para a próxima abertura", [a["open"] for a in abertas] == [True, False, True, False])
    ok("as configurações continuaram", json.loads(config.read_text("utf-8"))["nicknames"][0] == "Principal")
    return falhas


if __name__ == "__main__":
    if os.environ.get("CI") != "true":
        sys.exit("Este teste troca o app instalado nesta máquina. Ele roda no GitHub.")
    primeiro = compila()
    threading.Thread(target=http.server.ThreadingHTTPServer(("127.0.0.1", PORTA), Servidor).serve_forever, daemon=True).start()
    problemas = testa("agora", primeiro) + testa("fechar", primeiro)
    print(f"\n{'REPROVADO: ' + ', '.join(problemas) if problemas else 'APROVADO'}")
    sys.exit(1 if problemas else 0)
