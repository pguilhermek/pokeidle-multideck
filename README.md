<div align="center">

# PokeIdle MultiDeck

**Até 4 contas do [pokeidle.io](https://pokeidle.io/) em uma janela só, sem deixar o navegador aberto.**

Para Windows e Linux · Interface em português

[Baixar](../../releases/latest) · [Como usar](#como-usar) · [Regras do jogo](#regras-do-jogo) · [Dúvidas](#dúvidas)

[![Testes e pacotes](../../actions/workflows/testes-e-pacotes.yml/badge.svg?branch=main)](../../actions/workflows/testes-e-pacotes.yml)

</div>

![Quatro contas em grade, com o painel de XP, lucro e suprimentos ao lado](docs/imagens/painel.png)
<p align="center"><sub>Interface do app com dados de exemplo.</sub></p>

O pokeidle.io só rende enquanto a página está aberta. Com várias contas, isso costuma significar várias janelas do navegador ligadas o dia todo. O MultiDeck junta tudo em um app pequeno, mostra como cada conta está indo e avisa quando alguma para.

Inspirado em ferramentas que aparecem em lives de streamers.

> **Projeto de fã, independente.** Não tem vínculo com o pokeidle.io, a Nintendo, a Game Freak, a Creatures ou The Pokémon Company.

## O que ele faz

- **4 contas separadas.** Cada uma tem o próprio login, guardado separado dos outros. O jogo carregado é dividido entre elas, para gastar menos memória.
- **5 formas de organizar a tela.** Uma conta, duas lado a lado, duas empilhadas, quatro em grade, ou uma grande com três ao lado.
- **Painel único.** XP/h, lucro/h, abates/h, nível, hunt e suprimentos de todas as contas.
- **HxH (Hunt x Hunt).** Um botão que diz, para a conta em foco, qual hunt rende mais XP agora e em que nível do Pokemon vale trocar para a próxima. Calcula na hora, avisa quando a troca chega e mostra o previsto ao lado do real.
- **Alertas** na área de trabalho e, se você quiser, no Discord.
- **Stand-by automático.** Só as contas na tela são desenhadas. As outras continuam conectadas, gastando bem menos processador.
- **Fica na bandeja.** Fechar no `X` esconde a janela, e as contas continuam.
- **Pop-ups como no navegador.** Votação, Tracker, pagamento e outros links abrem em uma janela própria, com o login da conta que você clicou.
- **Controles por conta.** Som, zoom, recarregar, apelido e ligar ou desligar.
- **Volta como estava.** Ao abrir, religa as contas que estavam ligadas.
- **Atualização dentro do app.** Baixa em segundo plano e só instala quando você mandar.
- **Lives.** Twitch ou Kick em um painel lateral.
- **Wiki.** A Wiki do próprio jogo em um painel lateral, com busca em todos os capítulos, sem sair da hunt.
- **Modo privacidade.** Esconde os nomes das contas na interface do app, útil para quem transmite.

## Regras do jogo

Resumo dos [termos do pokeidle.io](https://pokeidle.io/terms) consultados em 29/12/2026. Eles podem mudar, e o que vale é o texto oficial.

| O que dizem os termos | Como o app se encaixa |
|---|---|
| Cada pessoa pode ter **até 4 contas**, somando todas as redes e aparelhos. Passar disso leva ao banimento de todas. | O app tem 4 espaços. Contas que você usa em outros lugares também entram no limite. |
| Ferramentas que só consultam dados e capturam métricas são permitidas. | O painel apenas lê o texto que já aparece na tela. |
| Nenhum programa de fora pode jogar, clicar ou negociar por você. | O app não clica nem joga. A única ação automática é recarregar uma página travada, e dá para desligar. |
| É proibido jogar por VPN, VPS ou proxy. | O app usa a sua conexão normal e não oferece nada disso. |

Você é responsável pelo uso das suas contas. O app não foi avaliado nem aprovado pela equipe do jogo.

## Instalar

Baixe o arquivo do seu sistema na [última versão](../../releases/latest).

### Windows

Precisa de Windows 10 ou 11, de 64 bits.

1. Baixe e abra o arquivo que termina em **`-setup.exe`**.
2. Se aparecer "O Windows protegeu o computador", clique em **Mais informações** e em **Executar assim mesmo**. O aviso pode surgir porque o instalador ainda não tem assinatura digital.

### Debian e Ubuntu

```bash
sudo apt install ./PokeIdle.MultiDeck_*_amd64.deb
```

### Fedora

```bash
sudo dnf install ./PokeIdle.MultiDeck-*.x86_64.rpm
```

Cada versão só é publicada depois de os pacotes serem instalados e abertos automaticamente no Windows, no Debian 12 e 13, no Ubuntu 22.04 e 24.04 e no Fedora.

## Como usar

1. Escolha uma conta na barra de cima e clique em **▶ Iniciar**.
2. Entre na sua conta na própria página do jogo. O login fica salvo para as próximas vezes.
3. Repita para as outras contas. Contas desligadas não gastam memória.
4. Escolha a organização da tela: `1×1`, `1×2`, `2×1`, `2×2` ou `1+3`.
5. Abra o **📊 Painel** para acompanhar todas de uma vez.
6. Feche no `X` para deixar rodando na bandeja. Para encerrar de verdade, use **Sair completamente** no ícone da bandeja.

> **Para gastar menos,** use `1×1` ou deixe o app na bandeja. Cada conta visível custa processador e placa de vídeo.

### Atualizar

O app procura versões novas ao abrir e a cada 4 horas. Para procurar na hora, use **⚙️ Configurações → Procurar atualizações**.

O download acontece com as contas rodando. Quando termina, aparece um botão verde na barra de baixo, e você escolhe **Atualizar agora** ou **Instalar quando eu fechar**. O jogo só rende com a página aberta, então atualizar causa uma pausa curta. Prefira não fazer isso no meio de um boss.

No Linux, o sistema pede a senha do computador. Quem tem a versão 0.1.0 precisa instalar a 0.1.1 manualmente uma vez.

### Alertas

| Alerta | Quando aparece |
|---|---|
| Conta aberta em outro lugar | O jogo pausou a conta porque ela abriu em outro aparelho. O app só avisa. |
| Conexão instável | A conta está reconectando ou com a tela vazia há 20 segundos. |
| Página recarregada | A página ficou travada por 60 segundos e o app a recarregou, junto com as outras contas que pararam com ela. |
| Produção parada | A conta está há 5 minutos sem ganhar XP. |
| Hunt não voltou | Uma conta que estava caçando foi reaberta e, em 2 minutos, não voltou para a hunt. |
| Pokemon caiu | O Pokemon em campo ou o time todo caiu, com ou sem revive. Se ele continua caindo, vem um resumo a cada 5 minutos, com as quedas e os revives gastos. |
| Captura | Cada Pokemon capturado, com conta, nível, P, IV, Q, N e se é shiny. Aparece mesmo com os avisos do jogo desligados, só como notificação do sistema, e some sozinha. |
| Suprimentos baixos | Menos de 5 poções, 10 Pokébolas ou 5 revives. Vêm desligados, e cada um tem a própria opção. |
| Outra hunt rende mais | Uma hunt medida ou calculada com o mesmo Pokemon rende mais que a atual, além da margem de erro. O app só recomenda, não troca. |
| Votação liberada | A conta já pode votar no IdleHub.io, o voto que rende diamantes. Um aviso por vez, para cada conta. O app não vota. |

Os tempos e quantidades de produção parada e suprimentos podem ser mudados em **⚙️ Configurações**. Lá também dá para desligar o recarregamento automático e os avisos de conexão, de quedas, de capturas, de hunt e de votação.

Para o lembrete da votação acertar a hora, abra o **Vote & Ganhe** do jogo uma vez em cada conta: é ali que aparece quanto falta para o próximo voto. Sem isso, o app avisa quando o jogo marca o voto como disponível ou, no máximo, um dia depois.

![Tela de configurações, com opções de desempenho, alertas e Discord](docs/imagens/configuracoes.png)

**Para receber no Discord:** no seu servidor, abra *Editar canal → Integrações → Webhooks*, crie um webhook, copie o endereço e cole nas configurações do app. O botão **Testar Webhook** envia uma mensagem de teste. Não divulgue esse endereço: quem o tiver consegue postar no seu canal.

## Quanto ele pesa

| | Conta na tela | Mesma conta, app na bandeja |
|---|---|---|
| **Processador** | cerca de 22% do total | cerca de 1,5% do total |
| **Memória** | cerca de 600 MB | cerca de 600 MB |

Medido com uma conta real em um notebook com Ryzen 5 3500U e Debian 13. O resultado muda conforme o computador e o que está acontecendo no jogo. Ainda não há medição com contas reais no Windows.

A memória não cai muito no stand-by porque a página precisa continuar carregada para a conta não desconectar. As contas dividem o mesmo jogo, então as outras gastam menos que a primeira. Com 4 contas na tela de login, no Linux, o app gasta entre 1,1 e 1,35 GB, contra 1,8 GB com as contas separadas. Ainda não há medição com 4 contas caçando.

Em troca, se uma conta trava, as outras param junto. Em cerca de um minuto o app recarrega todas.

No Linux, as contas só dividem o jogo com o WebKitGTK 2.52 ou mais novo. O 2.50, do Ubuntu 22.04, quebra nesse modo, então ali cada conta continua no próprio processo: gasta como antes, e uma conta travada não para as outras.

## Privacidade e segurança

- **Sua senha não passa pelo app.** Você a digita na página do jogo, e o app não a lê nem guarda. O que fica salvo é a sessão, como em um navegador.
- **Tudo fica no seu computador**, em uma pasta do seu usuário:
  - Windows: `%APPDATA%\PokeIdleMulti`
  - Linux: `~/.local/share/pokeidle-multideck`
- **O registro do aplicativo também fica só aí.** Ele tem erros do app, situação das contas, memória usada e números das hunts, com "1" a "4" no lugar do nick, e no máximo 20 MB. Não leva senha, chat, endereço de webhook nem links. Ele só sai do computador se você salvar e mandar para alguém.
- **O app não coleta nem envia dados para o autor.** Ele consulta o GitHub para saber se há versão nova. Também abre o pokeidle.io, os sites dos links em que você clica, a Twitch ou o Kick quando você usa as lives, e o Discord quando você configura um webhook. Esses sites têm as próprias regras de privacidade.
- **Não compartilhe essa pasta.** Ela contém as suas sessões e o webhook. Apagar a pasta remove os logins e as configurações.

## Dúvidas

<details>
<summary><b>As contas continuam rendendo com o app na bandeja?</b></summary>

Sim. A página continua aberta e conectada, só deixa de ser desenhada. Se o computador dormir ou desligar, elas param.
</details>

<details>
<summary><b>O app joga por mim?</b></summary>

Não. Quem caça sozinho é o próprio jogo, com as automações dele. O app só mantém as páginas abertas, mostra os números e avisa.
</details>

<details>
<summary><b>Dá para usar mais de 4 contas?</b></summary>

Não. O limite do app acompanha o limite por pessoa dos termos do jogo.
</details>

<details>
<summary><b>Minimizei a janela e o processador continua alto. Por quê?</b></summary>

No KDE com Wayland, o sistema não informa ao app que a janela foi minimizada. Feche no `X` para ir para a bandeja, que funciona em todos os casos.
</details>

<details>
<summary><b>Fechei a janela e não vejo o ícone na bandeja.</b></summary>

O GNOME não mostra ícones de bandeja sem uma extensão. Abra o app de novo pelo menu e a mesma janela volta.
</details>

<details>
<summary><b>O jogo ficou com menos animações. É normal?</b></summary>

Sim. A opção **Reduzir animações** vem ligada para deixar o jogo mais fluido. Você pode desligá-la nas configurações. No Windows, a mudança vale ao reabrir o app.
</details>

<details>
<summary><b>Como o app mede o rendimento de cada hunt?</b></summary>

O app soma os abates e o XP que entram entre uma leitura e outra, pela barra de XP do treinador. O resultado aparece no botão **📈 HxH**, para a conta em foco. As Coins só são medidas com o **Modo Economia** ligado no jogo ou com o painel **Sessão** aberto.

- Trocar de hunt ou de Pokemon começa outra medida. O número por hora que o jogo mostra não faz isso: ele mistura todas as hunts da sessão.
- O XP/h é ajustado para o bônus de XP que você tem agora, então um boost não favorece uma hunt.
- Se a equipe cai e volta do Centro em até 3 minutos, esse tempo conta como custo da hunt. O XP perdido na queda não entra.
- O lucro é o do jogo: desconta bolas, poções e Revives, e não soma a venda dos capturados.
- Com 3 abates o app já confere o cálculo, e pega só as diferenças grandes. Com 3 hordas de 16 abates a margem fica perto de ±7%, e diminui a cada horda.

</details>

<details>
<summary><b>Como o HxH calcula e recomenda uma hunt?</b></summary>

**XP/h = abates por hora × XP de cada abate × seu bônus de XP.** O botão **ℹ️** do HxH mostra essa conta com os números da sua hunt.

O app lê o cartão do Pokemon em campo: nível, IV, qualidade, potência, refino, a marca ▼ e o Z-Move. Com isso ele sabe a força do Pokemon e simula a luta em cada hunt, com a recarga dos golpes, a vantagem de tipo e o tempo de andar até o próximo selvagem. Não é preciso esperar nem um abate, nem deixar o XP/h na tela do jogo.

As fórmulas são do próprio jogo. As de dano, atributos e tempo dos golpes estão na Poképédia. As de XP e Coins por abate estão em um [arquivo público do site](https://pokeidle.io/shared/sell-value.mjs). Só o tempo entre um selvagem e o próximo é estimado pelo app, com hunts medidas em contas de verdade.

- **Só o XP/h decide.** As Coins aparecem ao lado, mas não mudam a recomendação.
- **Próxima troca.** O app refaz a conta para cada nível que o Pokemon vai subir. A troca é no nível em que outra hunt passa a render mais que a atual, ou quando o nível do treinador libera uma melhor. Perto desse nível as duas rendem quase o mesmo, então uma diferença pequena no cálculo já muda a troca em dezenas de níveis. O painel mostra essa faixa, que diminui conforme as duas hunts são medidas.
- **Teste** em vez de **Troque** significa que a diferença é pequena, e os primeiros abates confirmam.
- **Empate não paga troca.** Se duas hunts rendem quase o mesmo em todos os níveis, o app não manda ir de uma para a outra.
- **Os IVs de cada atributo.** O cartão mostra só a soma deles, e dois Pokemon com a mesma soma podem ter ataques bem diferentes. Nos iniciais a soma basta, porque eles nascem iguais para todo mundo. Nos capturados, o app procura no histórico das últimas 100 capturas do jogo. Se não achar, ou se o Pokemon tem refino, abra a ficha dele no jogo uma vez, com um clique no cartão, e o app guarda os valores. Enquanto ele não sabe, usa a média e avisa no painel.
- **Cada conta corrige o próprio cálculo.** O que ela rende de verdade em uma hunt ajusta essa hunt e, em parte, as outras. Valem a última hora de caça e até três antes dela, se o ritmo era o mesmo: quanto mais longa a medida, menos a sorte de alguns abates pesa. Se ele ganha um Z-Move ou o cartão dele muda, a medida recomeça.
- **Contas com um Pokemon igual dividem as medidas.** Com a mesma espécie, os mesmos stats e os mesmos golpes, como nos iniciais, o que uma conta mede vale para as outras. Se um só stat é diferente, cada Pokemon tem a própria conta e o próprio nível de troca. Em cada nível, pesa mais a medida feita mais perto dele: o XP/h de agora segue a própria conta, e a próxima troca segue quem já está mais perto dela. Por isso a troca fica no mesmo nível para todas.
- **A tela do jogo mostra outra média**, a da sessão inteira desde o último RESET. Por isso ela pode ser um pouco diferente do real que o HxH mostra.
- O golpe de área não entra no cálculo. A medida mostra quanto ele ajuda.
- Hunts em que o seu Pokemon cairia o tempo todo ficam fora da lista.
- A tipagem do dia entra na conta, porque dobra a força dos Pokemon daquele tipo. Ela muda às 18:00 de Brasília. As trocas previstas para depois disso supõem um dia comum, porque ninguém sabe a próxima tipagem.
- Os avisos chegam 10 minutos antes e na hora da troca, no máximo uma vez por dia para cada hunt. Dá para desligar nas configurações.

**Para conhecer as hunts, o app precisa ver o Mapa.** O nível de cada uma só aparece dentro do jogo. Abra o Mapa em modo **Lista**, uma vez em cada região, e espere uns 10 segundos em cada uma. Ele guarda os níveis para todas as contas, e só sugere hunts que o seu nível já libera.

**O cálculo é uma estimativa**, com margem perto de ±8% em uma hunt onde a conta nunca foi, e maior quando o app não sabe os IVs de cada atributo. Em 12 medidas de contas de verdade, ele errou 4% em média e 11% no pior caso. Quatro delas são de uma noite inteira de caça, em que o erro foi de 3% em média. Todas são de Pokemon iniciais: com capturados, shinies e lendários, as fórmulas são as mesmas do jogo, mas nenhuma hunt deles foi medida ainda. O gasto com poções segue quanto HP o seu Pokemon deve perder em cada hunt. O app avisa quando um golpe de lá pode tirar boa parte do HP, mas quem confirma é o teste.

**Para conferir o cálculo**, o [registro do aplicativo](#registro-do-aplicativo) traz uma tabela com o previsto e o real de cada 5 minutos de caça:

- `formula_`: só o que o cartão do Pokemon diz, sem correção.
- `chegada_`: o que o HxH dizia quando você chegou na hunt. `chegada_abates_ja_medidos` em 0 quer dizer que nem a conta nem outra com um Pokemon igual tinha medido aquela hunt.
- `hxh_`: o que ele dizia no começo daqueles 5 minutos, já corrigido pelas medidas.
- `real_`: o que aconteceu só naqueles 5 minutos.
- `sessao_do_jogo_`: o número por hora que o jogo mostra, da sessão inteira.
- As outras colunas em pares, terminadas em `_formula` e `_real`, comparam cada parte do cálculo: XP, ouro e segundos de cada abate, HP cheio, XP do nível e Nota.
- `troca_`: a próxima troca de hunt que o app previa. As linhas seguintes mostram se ela se confirmou.

**O app nunca troca de hunt.** Quem troca é você, no jogo. Se for seguir a recomendação, desligue a Melhor hunt do jogo, para ela não desfazer a sua escolha.
</details>

## Registro do aplicativo

Em ⚙️ Configurações, **💾 Salvar registro em Downloads** gera um arquivo só, que abre no Excel. Ele serve para achar defeitos depois de horas de uso, e para corrigir o cálculo do HxH. O app grava sozinho, e nada sai do seu computador sem você mandar.

Toda linha tem data, hora com segundos, fuso, versão do app e sistema. O que tem duração traz também o início.

- **App**: quando abriu e fechou, e quando o computador ficou suspenso. Um "abriu" sem "fechou" antes quer dizer que ele caiu ou foi encerrado à força.
- **Contas**: login, conexão perdida, tela vazia, página sem responder, aberta em outro lugar, e quanto tempo durou cada situação.
- **Consumo**: memória e processador a cada 5 minutos, e a leitura mais lenta do período.
- **Avisos** que o app deu. Da votação, também a hora esperada ao lado da hora em que o jogo mostrou o voto liberado.
- **Falhas** do app, da interface, das notificações, do Discord, da Wiki, das janelas e da atualização. Links, nomes e códigos são tirados da mensagem.
- **Dados que sumiram da página** por mais de 5 minutos, o que costuma indicar uma mudança no jogo.
- **HxH**, em uma segunda tabela, embaixo: o previsto e o real.

## Como funciona por dentro

O app é feito em Rust com [Tauri](https://tauri.app/). Em vez de trazer um navegador inteiro junto, ele usa o que já existe no sistema: WebView2 no Windows e WebKitGTK no Linux. Por isso os instaladores têm entre 2 e 4 MB.

A cada 10 segundos, ele lê o texto visível de cada conta, e a marca de voto disponível, e tira dali os números do painel e os alertas. Se o jogo mudar a tela, essa leitura pode precisar de ajuste.

Quer rodar a partir do código, testar ou contribuir? Veja o [guia de desenvolvimento](CONTRIBUTING.md). As mudanças de cada versão estão no [histórico](CHANGELOG.md).

## Problemas e sugestões

Abra uma [issue](../../issues) com o seu sistema, a versão do app e o que aconteceu. Antes de enviar imagens, ligue o modo **👁️ Privacidade** e confira se nenhum nome ou webhook aparece. Esse modo não esconde o que está dentro da tela do jogo.

## Licença

Copyright (C) 2026 pguilhermek. Distribuído sob a [GPL-3.0](LICENSE).

Você pode usar, estudar, modificar e distribuir o app. Se distribuir uma versão modificada, precisa liberar o código dela com a mesma licença. O app é oferecido sem garantia.

Pokémon e os nomes relacionados são marcas dos seus respectivos donos.
