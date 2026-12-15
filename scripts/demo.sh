#!/usr/bin/env bash
# Simula uma sessão do Claude Code para ver todas as animações do mascote.
# Uso: scripts/demo.sh   (com o Claudinho aberto)
set -euo pipefail
TOKEN=$(cat "$HOME/.claudinho/token")
URL=http://127.0.0.1:47823/hook
SID="demo-$$"
CWD="$HOME/projetos/loja-api"

send() { curl -s -o /dev/null -H "x-claudinho-token: $TOKEN" "$URL" -d "$1"; }
pre()  { send "{\"hook_event_name\":\"PreToolUse\",\"session_id\":\"$SID\",\"cwd\":\"$CWD\",\"tool_name\":\"$1\",\"tool_input\":$2}"; sleep "${3:-4}"; }
post() { send "{\"hook_event_name\":\"PostToolUse\",\"session_id\":\"$SID\",\"cwd\":\"$CWD\",\"tool_name\":\"$1\",\"tool_input\":$2}"; }
step() { echo "→ $1"; }

step "início (acordando)";  send "{\"hook_event_name\":\"SessionStart\",\"session_id\":\"$SID\",\"cwd\":\"$CWD\",\"source\":\"startup\"}"; sleep 2
step "pensando";            send "{\"hook_event_name\":\"UserPromptSubmit\",\"session_id\":\"$SID\",\"cwd\":\"$CWD\",\"prompt\":\"corrige o bug do checkout com carrinho vazio e roda os testes\"}"; sleep 3
I='{"file_path":"'$CWD'/src/checkout.ts"}'
step "lendo";      pre Read "$I"; post Read "$I"
G='{"pattern":"emptyCart"}'
step "buscando";   pre Grep "$G"; post Grep "$G"
step "editando";   pre Edit "$I"; post Edit "$I"
W='{"url":"https://docs.stripe.com/api"}'
step "web";        pre WebFetch "$W"; post WebFetch "$W"
T='{"description":"Revisar cobertura de testes"}'
step "subagente";  pre Task "$T"; post Task "$T"
B='{"command":"npm test -- --coverage","description":"Rodar os testes com cobertura"}'
step "terminal";   pre Bash "$B" 3
step "pedindo permissão (clique na nuvem!)"
RESP=$(curl -s -H "x-claudinho-token: $TOKEN" "$URL" -d "{\"hook_event_name\":\"PermissionRequest\",\"session_id\":\"$SID\",\"cwd\":\"$CWD\",\"tool_name\":\"Bash\",\"tool_input\":$B,\"permission_suggestions\":[{\"type\":\"addRules\",\"rules\":[{\"toolName\":\"Bash\",\"ruleContent\":\"npm test:*\"}],\"behavior\":\"allow\",\"destination\":\"localSettings\"}]}")
echo "   resposta: ${RESP:-(vazia → terminal)}"
post Bash "$B"; sleep 2
step "pronto (feliz)"
send "{\"hook_event_name\":\"Stop\",\"session_id\":\"$SID\",\"cwd\":\"$CWD\",\"last_assistant_message\":\"Corrigi o checkout: carrinho vazio agora retorna emptyCart() em vez de quebrar. Os 42 testes passaram.\"}"
sleep 10
step "esperando você (acenando)"
send "{\"hook_event_name\":\"Notification\",\"session_id\":\"$SID\",\"cwd\":\"$CWD\",\"notification_type\":\"elicitation_dialog\",\"message\":\"Claude has a question for you\"}"
sleep 6
step "fim da sessão (dorme)"; send "{\"hook_event_name\":\"SessionEnd\",\"session_id\":\"$SID\",\"cwd\":\"$CWD\",\"reason\":\"other\"}"
