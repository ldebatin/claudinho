#!/usr/bin/env bash
# Atualiza a versão do app nos três lugares (tauri.conf.json, Cargo.toml, package.json).
# Uso: scripts/versao.sh 0.2.0
set -euo pipefail
V="${1:?uso: scripts/versao.sh X.Y.Z}"
[[ "$V" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "versão inválida: $V (use X.Y.Z)"; exit 1; }
cd "$(dirname "$0")/.."
node -e '
const fs = require("fs"), v = process.argv[1];
for (const f of ["src-tauri/tauri.conf.json", "package.json"]) {
  const j = JSON.parse(fs.readFileSync(f, "utf8")); j.version = v;
  fs.writeFileSync(f, JSON.stringify(j, null, 2) + "\n");
}
const c = "src-tauri/Cargo.toml";
fs.writeFileSync(c, fs.readFileSync(c, "utf8").replace(/^version = ".*"$/m, `version = "${v}"`));
' "$V"
(cd src-tauri && cargo update -p claudinho --offline >/dev/null 2>&1 || true)
echo "Versão $V. Faça o commit (branch + PR) e, depois do merge: git tag v$V && git push origin v$V"
