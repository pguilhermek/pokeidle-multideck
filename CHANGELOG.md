# Versões

## 0.1.2

- Botão **Criar conta nova** nos espaços desligados. Ele abre o jogo pelo convite do autor do app, que ganha uma parte do que a conta criada comprar ou depositar. O aviso fica ao lado do botão, e dá para desligar ali mesmo ou em ⚙️ Configurações.
- Contas que já existem abrem como antes, sem convite.

## 0.1.1

- O app procura versões novas ao abrir e a cada 4 horas, baixa com as contas rodando e avisa quando está pronta. Você escolhe entre atualizar agora ou ao fechar. Ele nunca reinicia sozinho.
- Botão **Procurar atualizações** em ⚙️ Configurações.
- Ao abrir, o app religa as contas que estavam ligadas, com a mesma organização de tela, som e zoom. Dá para desligar nas configurações.
- Aviso quando uma conta reaberta não volta para a hunt em 2 minutos.

**Quem tem a 0.1.0** precisa instalar esta versão manualmente, uma única vez. Os logins e as configurações continuam.

**No Linux,** o sistema pede a senha do computador a cada atualização.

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
