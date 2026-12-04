#!/usr/bin/env bash
# Создаёт пакет экрана интерфейса с предпросмотром: tools/dev/new-screen.sh web-home HomePage "Мой день"
# Пакет — библиотека с компонентом экрана и отдельной программой preview, которая показывает этот экран в оболочке.
set -euo pipefail
name="$1"; component="$2"; title="$3"
dir="crates/$name"; lib="inspector_${name//-/_}"
mkdir -p "$dir/src/bin"
cat > "$dir/Cargo.toml" <<TOML
[package]
name = "inspector-$name"
description = "Интерфейс: $title"
version.workspace = true
edition.workspace = true
license.workspace = true
publish.workspace = true

[lib]
path = "src/lib.rs"

[[bin]]
name = "preview"
path = "src/bin/preview.rs"

[dependencies]
inspector-web-ui = { path = "../web-ui" }
inspector-dto = { path = "../dto" }
leptos = { version = "0.8", features = ["csr"] }
leptos_router = "0.8"
chrono = { version = "0.4", default-features = false, features = ["serde", "std"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
wasm-bindgen = "0.2"
web-sys = "0.3"
console_error_panic_hook = "0.1"
TOML
cat > "$dir/index.html" <<HTML
<!doctype html>
<html lang="ru">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>$title · предпросмотр</title>
  <link data-trunk rel="css" href="../../design/styles/tokens.css">
  <link data-trunk rel="css" href="../../design/styles/app.css">
  <link data-trunk rel="copy-dir" href="../../design/fonts">
  <link data-trunk rel="rust" data-bin="preview">
</head>
<body></body>
</html>
HTML
cat > "$dir/src/lib.rs" <<RS
//! $title.
use inspector_web_ui::prelude::*;

#[component]
pub fn $component() -> impl IntoView {
    set_crumbs(|| vec![Crumb::here("$title")]);
    view! {
        <main class="page">
            <div class="page__head"><div><h1 class="page__title">"$title"</h1></div></div>
        </main>
    }
}
RS
cat > "$dir/src/bin/preview.rs" <<RS
//! Предпросмотр экрана в оболочке: trunk serve из папки пакета.
use $lib::$component;
use inspector_web_ui::ctx::provide_app;
use inspector_web_ui::prelude::*;
use inspector_web_ui::shell::Shell;
use leptos_router::components::{Route, Router, Routes};
use leptos_router::path;

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(|| {
        view! {
            <Router>
                {
                    provide_app();
                    view! {
                        <Shell>
                            <Routes fallback=|| view! { <main class="page"><p class="muted">"Этот экран в предпросмотр не входит"</p></main> }>
                                <Route path=path!("/") view=$component/>
                            </Routes>
                        </Shell>
                    }
                }
            </Router>
        }
    });
}
RS
echo "создан $dir"
