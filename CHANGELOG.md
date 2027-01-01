# Versões

## 0.1.8

- **Contas com um Pokemon igual trocam de hunt no mesmo nível.** Com a mesma espécie, os mesmos stats e os mesmos golpes, as contas agora somam o que cada uma mediu. Antes, com poucos minutos de caça, a sorte de cada conta empurrava a troca para um lado: dois Charizards iguais recebiam Nv 935 e Nv 978. O XP/h de agora continua seguindo a própria conta.
- **O cálculo agora usa o ataque de verdade de cada Pokemon.** O cartão do jogo mostra só a soma dos IVs, e o app a repartia por igual entre os atributos. Isso é certo nos iniciais, que nascem iguais para todo mundo, mas dois Pokemon capturados com a mesma soma podem ter ataques bem diferentes. Agora os IVs de cada atributo vêm do histórico das últimas 100 capturas do jogo, ou da ficha do Pokemon, que basta abrir uma vez. Sem eles, o painel avisa.
- **Refino e a marca ▼ entram no cálculo.** Cada ponto de refino soma no atributo em que foi posto, e um Pokemon desmoralizado bate 10% menos.
- **Cada Pokemon tem as próprias medidas.** Dois da mesma espécie na mesma conta não se misturam mais.
- **A próxima troca para de mudar de lugar.** O cálculo agora usa até 4 horas de caça no mesmo ritmo, e não só a última, então a sorte de alguns abates pesa menos. Em uma noite de verdade, a hunt da próxima troca de uma conta mudou 21 vezes. Com as mesmas medidas e o cálculo novo, nenhuma.
- **Hunts empatadas não pagam troca.** O HxH não manda mais ir de uma hunt para outra que rende quase o mesmo em todos os níveis.
- **Fim do alarme falso ao abrir o app.** Abates que chegavam juntos pareciam um Pokemon muito mais forte, e o HxH podia mandar para uma hunt alta demais. Agora são precisas 3 hordas para desmentir o cartão, e o aviso de troca só sai se a recomendação se mantém por um minuto.
- A próxima troca mostra a faixa de níveis em que ela pode cair, e o que fazer para diminuir a dúvida.
- Com poucos abates, o painel diz que a medida ainda é curta, em vez de dizer que o previsto confere.
- A barra de baixo mostra a hora do último aviso, e os avisos comuns saem dela depois de 10 minutos.
- **Um emoji no chat não atrapalha mais a leitura da conta.** Quando o texto era cortado no meio de um emoji, aquela leitura se perdia, com os avisos de queda dela. Se durasse um minuto, o app achava que a página tinha travado e recarregava todas as contas.
- O registro traz os IVs e o refino de cada atributo, quando o app sabe.
- O registro diz qual processo da página caiu, e de qual conta é cada leitura que falhou.

## 0.1.7

- **O HxH agora mede só a última hora de caça.** Antes ele juntava o dia inteiro, e as horas em que o Pokemon rendia menos puxavam para baixo o XP/h de agora e o nível da próxima troca. Em uma conta de verdade, ele mostrava 362M de XP/h quando o jogo já dava 386M.
- O previsto e o real do painel são do mesmo tempo de caça e do mesmo nível do Pokemon. Se o cartão ou os golpes dele mudam, a medida recomeça.
- "O previsto confere com o real" só aparece quando a diferença cabe na margem da medida.
- A lista das hunts já medidas mostra a última vez em cada uma, com o nível do Pokemon, em vez da média de 30 dias.
- **Registro do aplicativo.** O app anota os próprios erros, a situação de cada conta (travou, caiu, voltou, e em quanto tempo), os avisos que deu, a memória e o processador que usou, as janelas que recusou e os dados que sumiram da página do jogo. Serve para achar defeitos depois de horas de uso.
- **O registro também compara o HxH com o jogo.** A cada 5 minutos de caça, uma linha por conta traz o calculado e o real de cada fórmula: XP/h, abates, Coins, XP e ouro de cada abate, tempo de cada abate, HP, XP do nível, Nota, Shield e a próxima troca de hunt.
- **💾 Salvar registro em Downloads**, em ⚙️ Configurações, junta tudo em um arquivo que abre no Excel, com data, hora e fuso em toda linha. O arquivo fica só no seu computador, sem nick, senha, chat nem links, e tem limite de 20 MB.

## 0.1.6

- **HxH agora tem um botão próprio**, 📈 HxH, e saiu do Painel. Ele mostra a conta em foco: qual hunt rende mais XP agora, as melhores da lista e a próxima troca.
- **Diz o nível exato da próxima troca.** O app calcula em que nível do seu Pokemon outra hunt passa a render mais, em quanto tempo isso chega e quanto XP/h ela vai dar. Um aviso chega 10 minutos antes e outro na hora.
- **Não precisa esperar nem deixar o XP/h na tela do jogo.** O HxH lê o cartão do Pokemon e calcula na hora. Os 3 primeiros abates já começam a confirmar o número.
- **Previsto ao lado do real**, para você conferir, e um botão ℹ️ que abre a conta com os números da sua hunt. Cada conta corrige o próprio cálculo com o que ela rende de verdade.
- **Só o XP/h decide.** Antes, as Coins escolhiam entre hunts com menos de 10% de diferença.
- O Z-Move entra no cálculo, e um Pokemon com apelido é reconhecido pela espécie.
- **Notificação de cada captura**, com a conta, o Pokemon, nível, P, IV, Q, N e se é shiny. Aparece mesmo com os avisos e os sons do jogo desligados, e some sozinha. A de shiny tem som e fica guardada na central de notificações.
- **Alerta de queda**: o app avisa quando o seu Pokemon ou o time todo cai, com ou sem revive. Em um ciclo de revive, manda um resumo a cada 5 minutos, com as quedas e os revives gastos.
- **Poções, Pokébolas e revives agora têm um liga e desliga cada um, e vêm desligados.** Quem usa esses alertas precisa ligá-los de novo em ⚙️ Configurações. As quantidades continuam salvas.
- **Medidor de RAM certo no Windows.** Ele contava várias vezes a memória que os processos do app dividem e mostrava mais do que o real. Agora soma só a memória de cada processo, como o Gerenciador de Tarefas.

## 0.1.5

- **Depois de atualizar, entre de novo em cada conta, uma única vez.** Elas ficam paradas até você entrar, então não atualize no meio de um boss nem na hora de dormir. As próximas aberturas voltam a manter o login.
- **Menos memória com várias contas.** As contas agora dividem o mesmo jogo, como no multi do site. Com 4 contas na tela de login, no Linux, o app passou de 1,8 GB para entre 1,1 e 1,35 GB. No Linux, precisa do WebKitGTK 2.52 ou mais novo. No Ubuntu 22.04, o gasto continua o mesmo.
- **Se uma conta trava, as outras param junto.** Em cerca de um minuto, o app encerra a página travada e recarrega todas. Antes, no Linux, uma página travada de vez não voltava.
- **Pop-ups e abas novas abrem, como no navegador.** Votação, Tracker, termos, vínculo de contas, pagamento, Discord e o chat solto do jogo agora abrem em uma janela do app, já com o login da conta que pediu. Antes, o clique não fazia nada.
- O título dessas janelas mostra o site e o número da conta. Links e logins das Lives também funcionam.
- **Lembrete da votação**: o app avisa, conta por conta, quando o voto do Vote & Ganhe libera. Ele só avisa, quem vota é você. Dá para desligar em ⚙️ Configurações.
- **Botão Wiki**: a Wiki do próprio jogo em um painel ao lado das contas, com busca dentro de todos os capítulos. Ela vem direto do site, então acompanha as atualizações do jogo. Os números que o jogo só mostra depois do login aparecem como "?".
- Em janela estreita, os botões do topo mostram só o ícone, em vez de sair da tela.

## 0.1.4

- **O HxH calcula assim que a conta entra na hunt**, sem esperar 3 hordas. A força do Pokemon agora sai do cartão dele: nível, IV, qualidade e potência. Em 7 hunts medidas em contas de verdade, o cálculo errou 4% em média e 9% no pior caso.
- O aviso "Hunt fácil demais para comparar" só aparece quando o cartão não basta, como em um Pokemon com apelido.
- As Coins calculadas seguem o HP que o Pokemon deve perder em cada hunt. Antes, algumas apareciam com milhões de prejuízo por hora.
- Hunts em que o seu Pokemon cairia o tempo todo ficam fora da lista. Nas outras, o app avisa quando um golpe pode tirar boa parte do HP.
- Pokemon com refino ("+5" ao lado do nome) é reconhecido pela espécie.

## 0.1.3

- **HxH mais certeiro no dia do tipo.** O cálculo ignorava o Shield do Novato e tratava os selvagens do tipo do dia como mais fortes. Em uma conta de verdade, isso fazia uma hunt de 900 abates/h aparecer com 433. Agora a conta dá 923.
- As Coins das hunts calculadas levam em conta quanto o seu Pokemon apanha em cada uma. Antes, uma hunt fácil herdava o gasto com poções de uma difícil.

## 0.1.2

- **HxH, a comparação de hunts** no Painel. A hunt atual é medida em 3 hordas, com a margem de erro ao lado: XP/h, lucro/h, abates/h e idas ao Centro, com histórico de 30 dias por conta. Precisa do Modo Economia ligado no jogo ou do painel Sessão aberto.
- **As outras hunts são calculadas na hora**, com as fórmulas que o jogo publica e o mesmo Pokemon, sem ir até elas. Para o app conhecer as hunts, abra o Mapa do jogo em modo Lista, uma vez em cada região.
- **Recomendação** de ficar, trocar ou testar outra. Vence a de mais XP/h, e as Coins decidem quando a diferença é menor que 10%. Um aviso opcional chega quando outra hunt rende mais. O app só lê e recomenda: quem troca de hunt é você.
- O painel mostra o nome completo das hunts de Outland. Antes, aparecia só a Outland, sem o Pokemon.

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
