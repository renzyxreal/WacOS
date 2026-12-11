# Calendário do WacOS

## Google Calendar

No Calendário, escolha **Conectar Google Calendar** na barra lateral (ou pressione
**Ctrl+G**). Selecione sua conta e autorize o acesso no navegador. Ao voltar ao
aplicativo, os calendários da conta aparecem na barra lateral. Marque os que
deseja exibir.

Use **Calendário para novos eventos** para escolher o destino de novos eventos.
Com um calendário do Google selecionado, o botão **+** abre o editor de eventos
com título, início, fim, opção de dia inteiro e notas. Clique duas vezes em um
evento para editá-lo. Use o menu de contexto ou a tecla **Delete** para apagá-lo.
O Calendário respeita as permissões da conta. Em séries recorrentes, edições e
exclusões afetam a ocorrência selecionada.

As alterações são enviadas ao Google ao salvar. Eventos criados ou atualizados
fora do WacOS aparecem na próxima sincronização do período exibido. Use
**Sincronizar agora** para atualizar manualmente. Cada instalação permite conectar
uma conta e exibir vários calendários dela.

**Desconectar neste dispositivo** remove a sessão do aplicativo. Para revogar
também a autorização no Google, use a página de
[conexões da Conta Google](https://myaccount.google.com/connections).
O Windows protege o token de atualização com DPAPI para o usuário atual.

## Configuração OAuth

Para distribuir o Calendário com login direto, habilite a **Google Calendar API**
no projeto do WacOS no Google Cloud e registre um cliente OAuth do tipo
**Aplicativo para computador**. Configure a tela de consentimento com os escopos
`calendar.events` e `calendar.calendarlist.readonly`. Forneça o ID e o segredo
do cliente via `WACOS_GOOGLE_CLIENT_ID` e `WACOS_GOOGLE_CLIENT_SECRET` no
ambiente do build. Os binários de desenvolvimento também aceitam essas variáveis
no ambiente de execução. [OAuth para aplicativos instalados](https://developers.google.com/identity/protocols/oauth2/native-app)
e [escopos da Calendar API](https://developers.google.com/workspace/calendar/api/auth).

Para testar sem configuração no build, baixe o JSON desse cliente Desktop no
Google Cloud. Use **Ctrl+Shift+G** (ou clique com o botão direito no botão de
conexão), escolha **Configurar cliente OAuth** e selecione o arquivo. Se a tela
de consentimento estiver em modo de teste, inclua a conta utilizada na lista de
usuários de teste. Mantenha o JSON fora do repositório.

No Windows, execute `cargo test --locked -p wacos-calendario` a partir de
`rust-teste` para verificar o retorno OAuth, a sincronização com respostas
simuladas e o armazenamento protegido.
