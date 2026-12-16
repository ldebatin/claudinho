# Claudinho

Um mascote em pixel-art que mora na sua tela e acompanha o **Claude Code**: mostra o que o Claude está fazendo, avisa quando ele precisa de você e deixa aprovar pedidos de permissão sem voltar para o terminal.

Multiplataforma (macOS, Windows e Linux), feito com [Tauri 2](https://tauri.app).

## O que ele faz

### Mascote

- **Flutua sobre as outras janelas.** Você pode arrastar para qualquer lugar ou **arremessar**: ele voa girando, quica nas bordas da tela e para com atrito. A posição fica salva.
- **Uma animação para cada ação do Claude:**

  | Situação | Animação |
  |---|---|
  | Pensando | reticências piscando sobre a cabeça |
  | Lendo arquivo | livro aberto, olhos acompanhando |
  | Editando arquivo | teclado, digitando |
  | Rodando comando | terminal ao lado |
  | Buscando no código | lupa |
  | Acessando a web | globo girando |
  | Subagente trabalhando | mini-clone pulando ao lado |
  | **Pedindo permissão** | pula sem parar, olhos arregalados, braços balançando e um "!" amarelo |
  | **Pergunta esperando você no terminal** | acena |
  | Terminou o turno | feliz, com brilhinhos |
  | Parado há mais de 10 minutos | dorme (zzz) |
  | Pendurado no mouse / arremessado | esperneia / gira |
  | Compactando a conversa | arruma as malas: a tampa abre e fecha, as coisas pulam para dentro |
  | Música nova no Spotify | põe fones de ouvido e dança, com notas musicais |

- **Pedidos de permissão têm prioridade** sobre qualquer outra animação. Se o mascote estiver escondido, ele reaparece sozinho.

### Nuvem de diálogo

Fica acima do mascote (ou abaixo, se não houver espaço) e mostra:

- **No título, de onde é a sessão**: o nome da worktree, se o Claude está numa worktree (ex.: `⧉ 18981`); senão, a branch do Git (ex.: `⎇ feature/16005`); fora de um repositório, o nome da pasta. Assim, duas abas na mesma branch em worktrees diferentes ficam distinguíveis. A worktree vale também quando a sessão foi aberta em outra pasta (por exemplo, no repositório principal) e as ferramentas mexem na worktree por caminho absoluto, seja no arquivo editado ou num `cd` do Bash. Passando o mouse, aparecem o caminho completo e a branch da worktree.
- **Quanto do contexto a conversa está usando**, ao lado do título (ex.: `152k · 74%`), em verde, amarelo ou vermelho. Acima de 90%, a nuvem avisa que a compactação automática deve acontecer em breve. O percentual usa o ponto em que a própria sessão já compactou antes; numa sessão que ainda não compactou, aparece só o total de tokens (o tamanho da janela varia por sessão e não aparece no transcript).
- **Um histórico curto do turno**: as duas últimas ações, mais apagadas, e a atual em destaque (ex.: "Lendo CTe.java", "Rodar os testes", "Pensando…"). Uma ação rápida não some quando o Claude volta a pensar; ações que falharam aparecem com ✗.
- **Pedidos de permissão** com os botões **Aprovar**, **Sempre**, **Negar** e **Terminal**. A nuvem diz o que **Sempre** libera (ex.: `Bash(npm test:*)`) e grava a regra em `.claude/settings.local.json` do projeto, para o mesmo pedido não voltar em nenhuma aba. A regra vem da sugestão do Claude Code; sem sugestão, o Claudinho usa uma regra estreita: o comando Bash exato, o domínio do WebFetch ou a ferramenta MCP. Mudança de modo (ex.: aceitar edições) continua valendo só na sessão.
- **O resumo final** quando o Claude termina o turno.
- **"Tocando agora"**, com capa do disco, música, artista e álbum, quando o Spotify troca de faixa.

Clique no mascote para ver a **lista de sessões** na nuvem: uma linha por sessão, com o título (worktree, branch ou pasta), o status, o uso de contexto e há quanto tempo o turno está rodando. Clicar numa sessão **fixa** a nuvem e o mascote nela (📌); pedidos de permissão e perguntas de outras sessões continuam passando na frente. Clicar de novo na sessão fixada, ou em **Seguir automático**, volta ao foco automático. A lista fecha sozinha em 20 segundos, no × ou com Esc.

Quando duas abas pedem permissão ao mesmo tempo, a nuvem mostra **"1 de 2"** com setas para ver cada pedido; decidir um passa para o próximo.

Se uma sessão "trabalhando" fica quieta demais (**5 minutos** sem nenhum evento enquanto pensa, ou **10 minutos** com uma ferramenta rodando), a nuvem avisa que ela pode estar parada, e a lista de sessões marca "parada há X min?". Um build longo pode ser normal; um comando esperando algo que nunca chega, não.

Quando um turno de **10 minutos ou mais** termina, o Claudinho manda uma **notificação do sistema** com o título da sessão, a duração e o começo da resposta final, para você saber que pode voltar ao terminal. Para testar sem esperar: `curl -X POST -H "x-claudinho-token: $(cat ~/.claudinho/token)" 127.0.0.1:47823/demo/turno-longo`.

No menu da barra, **Resumo de hoje** mostra quantos turnos o Claude fez no dia, o tempo total trabalhando, o maior turno, quantas permissões foram pedidas e o tempo de cada sessão (pelo título: worktree, branch ou pasta).

Clique na nuvem (ou em **Abrir detalhes**, na lista) para abrir a **janela de detalhes**, com todas as sessões, prompts, histórico de ações e respostas finais.

### Spotify

A cada **música nova**, o mascote dança e a nuvem mostra o cartão "Tocando agora". Pausar e voltar a tocar a mesma faixa não repete o aviso, e anúncios são ignorados. Não precisa de login nem de chave de API.

| Sistema | De onde vem a música | Capa |
|---|---|---|
| macOS | aviso que o app do Spotify envia ao sistema a cada troca de faixa | buscada no Spotify pelo link da faixa (oEmbed público) |
| Windows | controles de mídia do sistema (SMTC), consultados a cada 2 s | fornecida pelo Windows |
| Linux | D-Bus, padrão MPRIS (`org.mpris.MediaPlayer2.spotify`), consultado a cada 2 s | link fornecido pelo Spotify |

Funciona com o **app desktop** do Spotify; o player web não envia esses avisos. Para desligar, desmarque **Avisar músicas do Spotify** no menu da barra.

## Como funciona

```
Claude Code ──(hooks HTTP)──▶ 127.0.0.1:47823/hook ──▶ Claudinho (Rust) ──evento──▶ mascote + nuvem
            ◀──────────── decisão allow/deny ◀──────────── clique em Aprovar/Negar
```

- O Claude Code tem hooks do tipo `http`. O Claudinho registra um único endpoint para os eventos `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `PermissionRequest`, `Notification`, `PreCompact`, `Stop` e `SessionEnd`.
- O uso de contexto vem do transcript da sessão (`transcript_path`): o app lê só o que foi acrescentado desde a última leitura.
- No `PermissionRequest`, a requisição fica aberta até você clicar. Se ninguém responder em 2 minutos, ou se você clicar em **Terminal**, o app devolve uma resposta vazia e o Claude Code mostra o diálogo normal no terminal. **Ele nunca aprova sozinho.**
- Se o app estiver fechado, os hooks falham sem bloquear nada e o Claude Code segue normalmente.
- Os hooks levam um token (`~/.claudinho/token`) no header `x-claudinho-token`, para que páginas web ou outros processos não injetem eventos.
- Ao abrir, o app confere se os hooks instalados cobrem todos os eventos desta versão e os atualiza sozinho, se preciso.
- Sessões sem atividade há mais de 3 horas são esquecidas.

## Instalação e uso

### Pré-requisitos

- **Node 20+** e **Rust** (instalado com `rustup`).
- As dependências do Tauri para o seu sistema: veja [os pré-requisitos do Tauri](https://tauri.app/start/prerequisites/).
  - **Windows:** Microsoft C++ Build Tools e WebView2 (já vem no Windows 10/11).
  - **Linux:** além dos pacotes do Tauri (WebKitGTK etc.), `libdbus-1-dev` para a integração com o Spotify.

### Instalando a versão pronta

Baixe o instalador do seu sistema no [último Release](https://github.com/ldebatin/claudinho/releases/latest): `.dmg` (macOS; `aarch64` para Apple Silicon, `x64` para Intel), `.msi`/`.exe` (Windows) ou `.deb`/`.rpm`/`.AppImage` (Linux).

> **macOS:** o app ainda não é assinado pela Apple. Se o sistema disser que ele "está danificado" ou que "não pode ser aberto", rode uma vez `xattr -cr /Applications/Claudinho.app` no Terminal.
>
> **Windows:** o SmartScreen pode avisar que o app é desconhecido; clique em **Mais informações → Executar assim mesmo**.

Depois de instalado, o Claudinho **se atualiza sozinho**: ele procura versões novas ao abrir e a cada 6 horas, avisa na nuvem e mostra **Instalar atualização** no menu da barra. A instalação só acontece quando você clica, e o app reinicia no fim. Só são aceitas atualizações assinadas com a chave do projeto.

### Rodando a partir do código

```bash
npm install
npm run tauri dev       # desenvolvimento
npm run tauri build     # gera o instalador: .app/.dmg (macOS), .msi/.exe (Windows), .deb/.rpm/.AppImage (Linux)
```

> Se o `npm run tauri dev` reclamar que não encontra o `cargo`, adicione `~/.cargo/bin` ao `PATH` do terminal.

### Instalando os hooks

Depois de abrir, clique no ícone do Claudinho na **barra de menus** (bandeja, no Windows e no Linux) e escolha **Instalar hooks no Claude Code**. O app:

1. faz backup em `~/.claude/settings.json.claudinho-bak`;
2. **adiciona** os hooks dele sem mexer nos que já existem;
3. pode removê-los pelo mesmo menu.

As sessões do Claude Code abertas **depois** da instalação já aparecem no mascote.

### Menu da barra

| Item | O que faz |
|---|---|
| Hooks instalados ✓ / Hooks não instalados | mostra o estado dos hooks |
| Resumo de hoje | turnos do dia, tempo com o Claude trabalhando, pedidos de permissão e o tempo de cada sessão; zera à meia-noite |
| Abrir detalhes | abre a janela de detalhes |
| Esconder / Mostrar o mascote | esconde o mascote sem fechar o app |
| Chamar o mascote de volta | traz o mascote para o canto da tela (útil se ele foi arremessado para outro monitor) |
| Avisar músicas do Spotify | liga/desliga os avisos de música |
| Notificar turnos longos (10 min ou mais) | liga/desliga a notificação do sistema quando um turno longo termina |
| Instalar / Remover hooks no Claude Code | instala ou remove os hooks |
| Claudinho X.Y.Z | versão instalada |
| Procurar atualizações / Instalar atualização | procura uma versão nova ou instala a encontrada (o app reinicia) |
| Sair do Claudinho | fecha o app |

### Arquivos do usuário

| Arquivo | Conteúdo |
|---|---|
| `~/.claudinho/token` | token que autentica os hooks (criado na primeira execução) |
| `~/.claudinho/config.json` | preferências, ex.: `{"spotify": false}` |
| `~/.claudinho/resumo.json` | números do resumo de hoje (sobrevivem a reinícios do app) |
| `~/.claude/settings.json.claudinho-bak` | backup feito antes de instalar os hooks |

### Demonstrações

Com o app aberto, rode `scripts/demo.sh` para ver todas as animações sem precisar do Claude Code. No passo do pedido de permissão, a demo espera você clicar na nuvem.

## Lançando uma versão

O GitHub Actions compila e testa nos três sistemas a cada PR (`.github/workflows/ci.yml`). Para publicar uma versão:

```bash
scripts/versao.sh 0.2.0                  # atualiza a versão (tauri.conf.json, Cargo.toml, package.json)
# commit numa branch, PR e merge na main
git tag v0.2.0 && git push origin v0.2.0
```

A tag dispara `.github/workflows/release.yml`, que gera os instaladores de macOS (Apple Silicon e Intel), Windows e Linux, assina as atualizações e publica o Release com o `latest.json` que o app consulta.

A assinatura usa a chave privada guardada no secret `TAURI_SIGNING_PRIVATE_KEY` do repositório; a chave pública fica em `src-tauri/tauri.conf.json`. **Se a chave privada for perdida, quem já tem o app instalado não consegue mais receber atualizações** e precisa reinstalar manualmente.

## Estrutura

```
src/                       interface (TypeScript, uma página para todas as janelas)
  main.ts                  carrega o módulo de cada janela
  pet.ts / .css            mascote: sprite SVG, animações, arrastar e arremessar
  bubble.ts / .css         nuvem: título (worktree, branch ou pasta), histórico, permissões e "Tocando agora"
  details.ts / .css        janela de detalhes
  shared.ts                tipos e regra de "humor" (qual animação mostrar)
src-tauri/src/             núcleo (Rust)
  lib.rs                   janelas, posição da nuvem, menu da barra
  server.rs                servidor HTTP (axum) que recebe os hooks e as demos
  state.rs                 estado das sessões, worktree e branch do Git e frases do que cada ferramenta faz
  hooks.rs                 instala, atualiza e remove os hooks no ~/.claude/settings.json
  config.rs                preferências em ~/.claudinho/config.json
  context.rs               uso de contexto lido do transcript (tokens e limite de compactação)
  updates.rs               atualização automática pelos Releases do GitHub
  spotify/                 música tocando no Spotify (mod.rs comum + macos.rs, windows.rs, linux.rs)
scripts/                   demonstrações e versao.sh (atualiza a versão do app)
.github/workflows/         CI (testes nos 3 sistemas) e Release (instaladores + atualização)
```

## Próximos passos (ideias)

- Atalhos globais para aprovar e negar (ex.: ⌥⌘Y / ⌥⌘N).
- Mascote "andando" sozinho pela borda da tela quando ocioso.
- Resumo por IA do turno inteiro (ler o `transcript_path` e resumir com a API do Claude).
- Suporte a Codex e Gemini CLI.
