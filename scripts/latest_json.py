#!/usr/bin/env python3
"""Gera o latest.json, que é o arquivo que o app consulta para saber se há versão nova.

    python3 scripts/latest_json.py 0.1.1 notas.md pasta-com-os-pacotes > latest.json
"""
import json
import sys
from datetime import datetime, timezone
from pathlib import Path

REPO = "https://github.com/pguilhermek/pokeidle-multideck"
PACOTES = {"windows-x86_64-nsis": "-setup.exe", "linux-x86_64-deb": ".deb", "linux-x86_64-rpm": ".rpm"}


def gera(versao, notas, pasta):
    plataformas = {}
    for alvo, final in PACOTES.items():
        achados = [p for p in Path(pasta).rglob(f"*{final}") if versao in p.name]
        if len(achados) != 1:
            sys.exit(f"esperava um pacote {final} da versão {versao}, achei {len(achados)}")
        pacote = achados[0]
        assinatura = pacote.with_name(pacote.name + ".sig")
        if not assinatura.is_file():
            sys.exit(f"falta a assinatura de {pacote.name}: confira o segredo TAURI_SIGNING_PRIVATE_KEY")
        # O GitHub troca os espaços do nome por pontos ao publicar.
        nome = pacote.name.replace(" ", ".")
        plataformas[alvo] = {"url": f"{REPO}/releases/download/v{versao}/{nome}", "signature": assinatura.read_text().strip()}
    return {
        "version": versao,
        "notes": Path(notas).read_text("utf-8").strip(),
        "pub_date": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "platforms": plataformas,
    }


if __name__ == "__main__":
    print(json.dumps(gera(*sys.argv[1:4]), ensure_ascii=False, indent=2))
