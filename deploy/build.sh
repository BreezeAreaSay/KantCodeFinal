#!/usr/bin/env bash
# Собирает всё, что нужно для запуска: сервер, загрузчик и интерфейс. Запускать из корня проекта.
#   deploy/build.sh
# Нужны: Rust (rustup, цель wasm32-unknown-unknown) и trunk. Установка — в README, раздел «Развернуть на сервере».
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release -p inspector-server -p inspector-loader
(cd crates/web && trunk build --release)
mkdir -p bin
cp target/release/inspector target/release/inspector-loader bin/
echo "готово: bin/inspector, bin/inspector-loader, интерфейс в crates/web/dist"
