#!/usr/bin/env bash
# Assina o Arkan.app (local, "ad hoc": sem certificado da Apple) dizendo ao macOS que o app é
# identificado pelo nome, `dev.arkan.app`, e não pelo conteúdo deste build.
#
# Por quê: a assinatura ad hoc comum muda a cada compilação, e o macOS passa a tratar cada
# versão como um app novo: pergunta de novo se o Arkan pode ler a pasta Downloads (e o hub fica
# parado esperando a resposta). Com o requisito pelo nome, a permissão dada uma vez vale para as
# versões seguintes.
#
# Uso: scripts/macos-sign.sh <caminho do Arkan.app>
set -euo pipefail
APP="${1:?uso: scripts/macos-sign.sh <Arkan.app>}"

# de dentro para fora: bibliotecas (MoltenVK, cores), depois os programas ao lado do app
find "$APP/Contents/Frameworks" "$APP/Contents/Resources" -name '*.dylib' -exec codesign --force --sign - {} \; 2>/dev/null || true
for b in "$APP"/Contents/MacOS/*; do
  n="$(basename "$b")"
  [ "$n" = arkan-app ] && continue
  codesign --force --sign - -i "dev.arkan.$n" -r="designated => identifier \"dev.arkan.$n\"" "$b"
done
codesign --force --sign - -r='designated => identifier "dev.arkan.app"' "$APP"
codesign --verify --deep --strict "$APP"
