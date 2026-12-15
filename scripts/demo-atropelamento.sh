#!/usr/bin/env bash
# Roda a cena de teste do atropelamento (com o Claudinho aberto).
set -euo pipefail
curl -sf -X POST -H "x-claudinho-token: $(cat "$HOME/.claudinho/token")" http://127.0.0.1:47823/demo/truck && echo "🚚 lá vem o caminhão"
