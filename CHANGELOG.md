# Versões

## 0.1.0

Primeira versão, para Windows e Linux.

- Até 4 contas do pokeidle.io em sessões separadas, com layouts de 1 a 4 telas.
- Stand-by automático: só a conta na tela é desenhada. As outras seguem conectadas gastando o mínimo de processamento.
- Fechar no `X` deixa o app na bandeja. Abrir o app de novo traz a janela de volta.
- Painel com XP/h, lucro/h, nível, hunt e suprimentos de cada conta.
- Alertas na área de trabalho e no Discord: conta aberta em outro lugar, reconexão, produção parada e suprimentos baixos.
- Opção de reduzir as animações do jogo, ligada por padrão.

**Windows:** use o arquivo `-setup.exe`. Ele não é assinado, então o Windows pode mostrar "O Windows protegeu o computador": clique em **Mais informações** e em **Executar assim mesmo**.

**Debian e Ubuntu:** `sudo apt install ./arquivo.deb`. **Fedora:** `sudo dnf install ./arquivo.rpm`.

**Limitação conhecida:** no KDE com Wayland, minimizar não ativa o stand-by. Use o `X`.
