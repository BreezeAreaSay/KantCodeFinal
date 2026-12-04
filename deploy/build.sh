#!/usr/bin/env bash
# Собирает всё, что нужно для запуска: сервер, загрузчик и интерфейс. Запускать из корня проекта.
#   deploy/build.sh
# Нужны: Rust (rustup, цель wasm32-unknown-unknown) и trunk. Установка — в README, раздел «Развернуть на сервере».
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release -p inspector-server -p inspector-loader
(cd crates/web && trunk build --release)
mkdir -p bin
T="${CARGO_TARGET_DIR:-target}"
cp "$T/release/inspector" "$T/release/inspector-loader" bin/
echo "готово: bin/inspector, bin/inspector-loader, интерфейс в crates/web/dist"
