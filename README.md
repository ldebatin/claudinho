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
  | Música nova no Spotify | põe fones de ouvido e dança, com notas musicais |

- **Pedidos de permissão têm prioridade** sobre qualquer outra animação. Se o mascote estiver escondido, ele reaparece sozinho.

### Nuvem de diálogo

Fica acima do mascote (ou abaixo, se não houver espaço) e mostra:

- **No título, a branch do Git** onde o Claude está trabalhando (ex.: `⎇ feature/16005`). Fora de um repositório ou com HEAD destacado, mostra o nome da pasta. Passando o mouse, aparece o caminho completo.
- **Um histórico curto do turno**: as duas últimas ações, mais apagadas, e a atual em destaque (ex.: "Lendo CTe.java", "Rodar os testes", "Pensando…"). Uma ação rápida não some quando o Claude volta a pensar; ações que falharam aparecem com ✗.
- **Pedidos de permissão** com os botões **Aprovar**, **Sempre**, **Negar** e **Terminal**.
- **O resumo final** quando o Claude termina o turno.
- **"Tocando agora"**, com capa do disco, música, artista e álbum, quando o Spotify troca de faixa.

Clique no mascote (ou na nuvem) para abrir a **janela de detalhes**, com todas as sessões, prompts, histórico de ações e respostas finais.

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

- O Claude Code tem hooks do tipo `http`. O Claudinho registra um único endpoint para os eventos `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `PermissionRequest`, `Notification`, `Stop` e `SessionEnd`.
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

### Rodando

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
| Abrir detalhes | abre a janela de detalhes |
| Esconder / Mostrar o mascote | esconde o mascote sem fechar o app |
| Chamar o mascote de volta | traz o mascote para o canto da tela (útil se ele foi arremessado para outro monitor) |
| Avisar músicas do Spotify | liga/desliga os avisos de música |
| Instalar / Remover hooks no Claude Code | instala ou remove os hooks |
| Sair do Claudinho | fecha o app |

### Arquivos do usuário

| Arquivo | Conteúdo |
|---|---|
| `~/.claudinho/token` | token que autentica os hooks (criado na primeira execução) |
| `~/.claudinho/config.json` | preferências, ex.: `{"spotify": false}` |
| `~/.claude/settings.json.claudinho-bak` | backup feito antes de instalar os hooks |

### Demonstrações

Com o app aberto, rode `scripts/demo.sh` para ver todas as animações sem precisar do Claude Code. No passo do pedido de permissão, a demo espera você clicar na nuvem.

## Estrutura

```
src/                       interface (TypeScript, uma página para todas as janelas)
  main.ts                  carrega o módulo de cada janela
  pet.ts / .css            mascote: sprite SVG, animações, arrastar e arremessar
  bubble.ts / .css         nuvem: título com branch, histórico, permissões e "Tocando agora"
  details.ts / .css        janela de detalhes
  shared.ts                tipos e regra de "humor" (qual animação mostrar)
src-tauri/src/             núcleo (Rust)
  lib.rs                   janelas, posição da nuvem, menu da barra
  server.rs                servidor HTTP (axum) que recebe os hooks e as demos
  state.rs                 estado das sessões, branch do Git e frases do que cada ferramenta faz
  hooks.rs                 instala, atualiza e remove os hooks no ~/.claude/settings.json
  config.rs                preferências em ~/.claudinho/config.json
  spotify/                 música tocando no Spotify (mod.rs comum + macos.rs, windows.rs, linux.rs)
scripts/                   demonstrações
```

## Próximos passos (ideias)

- Atalhos globais para aprovar e negar (ex.: ⌥⌘Y / ⌥⌘N).
- Mascote "andando" sozinho pela borda da tela quando ocioso.
- Resumo por IA do turno inteiro (ler o `transcript_path` e resumir com a API do Claude).
- Suporte a Codex e Gemini CLI.
