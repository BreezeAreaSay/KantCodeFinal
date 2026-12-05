//! Сервер помощника жилищного инспектора.
//!
//!     inspector [serve]                       # сервер: запросы /api и собранный интерфейс
//!     inspector worker [--dry-run] [--once]   # обработчик заданий для локальной модели
//!     inspector recompute                     # пересчитать состояние всех открытых обращений
//!
//! Сервер не хранит состояния между запросами: всё лежит в базе, поэтому его можно запускать в нескольких копиях.
//! Описание запросов — docs/api.md, типы запросов и ответов — пакет `inspector-dto`.

mod app;
mod appeal;
mod auth;
mod companies;
mod db;
mod deadlines;
mod demo;
mod error;
mod events;
mod geocode;
mod houses;
mod import;
mod inbox;
mod intake;
mod letters;
mod load;
mod management;
mod meta;
mod overview;
mod params;
mod plan;
mod queue;
mod recompute;
mod search;
mod settings;
mod stages;
mod territory;
mod visits;
mod web;
mod worker;

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use axum::Router;
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post};
use inspector_domain::ProblemTypes;
use inspector_domain::calendar::{self, Calendar};
use tower_http::compression::CompressionLayer;

use crate::app::{App, AppState};
use crate::settings::Settings;

const USAGE: &str = "Помощник жилищного инспектора

    inspector [serve]                       сервер: запросы /api и собранный интерфейс
    inspector worker [--dry-run] [--once]   обработчик заданий для локальной модели
    inspector recompute                     пересчитать состояние всех открытых обращений
    inspector districts [--force] [--city N]
                                            закрепить округа за инспекторами, если ещё не закреплены; --force — заново,
                                            --city N — отдать Калининграду N инспекторов вместо доли по обращениям
    inspector rebalance [--dry-run]         раздать открытые обращения заново по округам, передачи пишутся в журнал
    inspector stages [--dry-run] [--force]  расставить открытые обращения по этапам: у администратора или у инспектора
                                            (без --force — только если у инспекторов ещё ничего нет)
    inspector demo                          добавить для показа неделю действий инспекторов (один раз) и расставить этапы
    inspector inbox-demo                    только движение во «Входящих»: ждут ответа, просрочены, ответ получен (один раз)

Настройки — переменные окружения или файл .env в корне проекта: DATABASE_URL, HOST, PORT, WEB_DIST,
OLLAMA_URL, LLM_MODEL, YANDEX_MAPS_JS_KEY, START_LAT, START_LON.";

/// Соединений с базой у сервера: столько же, сколько было у прежнего.
const POOL_SIZE: usize = 10;

fn app(pool_size: usize) -> Result<App, String> {
    let settings = Settings::load();
    let config = settings.root.join("config").join("problem_types.json");
    let types = if config.is_file() {
        ProblemTypes::from_path(&config)
    } else {
        ProblemTypes::load_default()
    }
    .map_err(|e| e.to_string())?;
    // производственный календарь нужен срокам УК; плохой файл — отказ запуска, а не ошибка посреди запроса
    let holidays = settings.root.join("config").join("holidays.json");
    if holidays.is_file() {
        Calendar::from_path(&holidays).map(calendar::install)
    } else {
        calendar::init()
    }
    .map_err(|e| e.to_string())?;
    let pool = db::pool(settings.database_url(), pool_size)?;
    Ok(App {
        pool,
        types,
        settings,
    })
}

fn router(app: AppState) -> Router {
    Router::new()
        .route("/api/meta", get(meta::meta))
        .route("/api/queue", get(queue::queue))
        .route("/api/appeals", post(intake::create_appeal))
        .route("/api/appeals/{appeal_id}", get(appeal::get_appeal))
        .route("/api/appeals/{appeal_id}/draft", post(letters::draft))
        .route("/api/appeals/{appeal_id}/events", post(events::add_event))
        .route("/api/letters/batch", post(letters::batch_draft))
        .route("/api/inbox", get(inbox::inbox))
        .route("/api/inbox/{appeal_id}/recipients", get(inbox::recipients))
        .route("/api/inbox/{appeal_id}/sent", post(inbox::sent))
        .route("/api/inbox/{appeal_id}/answer", post(inbox::answer))
        .route("/api/inbox/{appeal_id}/citizen-draft", get(inbox::citizen_draft))
        .route("/api/inbox/{appeal_id}/close", post(inbox::close))
        .route("/api/inbox/{appeal_id}/handover", get(inbox::handover_options).post(inbox::handover))
        .route("/api/import", post(import::import_file))
        .route("/api/search", get(search::search))
        .route("/api/houses", get(houses::find_houses))
        .route("/api/houses/hot", get(houses::get_hot_houses))
        .route("/api/houses/{house_id}", get(houses::get_house))
        .route("/api/companies", get(companies::find_companies))
        .route("/api/companies/{inn}", get(companies::get_company))
        .route("/api/deadlines", get(deadlines::deadlines))
        .route("/api/visits", get(visits::visits))
        .route("/api/visits/free-days", get(visits::free_days))
        .route("/api/geocode", get(geocode::geocode))
        .route("/api/overview", get(overview::overview))
        .route("/api/load", get(load::load))
        .route("/api/load/suggest", get(load::load_suggest))
        .route("/api/load/apply", post(load::load_apply))
        .route("/api/management/stats", get(management::stats))
        .route("/api/management/districts", get(management::districts))
        .route("/api/management/summary", get(management::summary))
        .route("/api/management/map", get(management::map))
        .route("/api/management/inspectors/{id}", get(management::inspector))
        .route("/api/management/appeals", get(management::appeals))
        .route_layer(from_fn_with_state(app.clone(), auth::authorize))
        .route("/api/auth/session", get(auth::session))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/auth/esia/start", get(auth::esia_start))
        .route("/api/auth/esia/callback", get(auth::esia_complete))
        .method_not_allowed_fallback(web::method_not_allowed)
        .fallback(web::fallback)
        // интерфейс (wasm) весит несколько мегабайт: сжатие сокращает первую загрузку в 3–4 раза
        .layer(CompressionLayer::new())
        .with_state(app)
}

/// Пересчёт всех открытых обращений одной транзакцией. Возвращает, сколько пересчитано.
async fn recompute_all(app: &App) -> Result<i64, String> {
    let failed = |e: error::ApiError| e.detail;
    let mut client = app
        .pool
        .get()
        .await
        .map_err(|e| format!("нет соединения с базой: {e}"))?;
    db::migrate(&client).await.map_err(failed)?;
    let tx = client.transaction().await.map_err(|e| e.to_string())?;
    let today = db::today_of(&tx).await.map_err(failed)?;
    let n = recompute::recompute(&tx, app, None, today)
        .await
        .map_err(failed)?;
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(n)
}

/// Загрузчик данных оставляет `appeal_state` пустой, а после смены дня состояние устаревает: в обоих случаях
/// очередь пересчитывается при запуске.
async fn recompute_if_stale(app: &App) -> Result<(), String> {
    let failed = |e: error::ApiError| e.detail;
    let client = app
        .pool
        .get()
        .await
        .map_err(|e| format!("нет соединения с базой: {e}"))?;
    db::migrate(&client).await.map_err(failed)?;
    let today = db::today_of(&client).await.map_err(failed)?;
    // строка без срока инспектора посчитана до его появления: её тоже досчитываем
    let stale: i64 = db::one(
        &client,
        "select count(*) n from appeals a left join appeal_state s on s.appeal_id = a.id
           where a.is_open and (s.appeal_id is null or s.as_of <> $1 or s.inspect_due is null)",
        &[&today],
    )
    .await
    .map_err(failed)?
    .try_get("n")
    .map_err(|e| e.to_string())?;
    drop(client);
    if stale > 0 {
        let started = Instant::now();
        let n = recompute_all(app).await?;
        tracing::info!(
            "состояние обращений пересчитано на {today}: {n} за {} мс",
            started.elapsed().as_millis()
        );
    }
    Ok(())
}

/// Столбец этапа обращения в базе, загруженной до «Входящих».
async fn ensure_stage_column(app: &App) -> Result<(), String> {
    let client = app.pool.get().await.map_err(|e| format!("нет соединения с базой: {e}"))?;
    stages::ensure_column(&client).await.map_err(|e| e.detail)
}

/// Закрепляет округа за инспекторами. Без `force` — только если закрепления ещё нет. Возвращает таблицу для печати.
async fn seed_districts(app: &App, force: bool, city: Option<usize>) -> Result<Option<String>, String> {
    let failed = |e: error::ApiError| e.detail;
    let mut client = app.pool.get().await.map_err(|e| format!("нет соединения с базой: {e}"))?;
    let tx = client.transaction().await.map_err(|e| e.to_string())?;
    let table = territory::seed(&tx, force, city).await.map_err(failed)?;
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(table.map(|table| territory::describe(&table)))
}

async fn shutdown() {
    let interrupt = tokio::signal::ctrl_c();
    let mut terminate =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
    tokio::select! {
        _ = interrupt => {}
        _ = async { match terminate.as_mut() { Some(s) => { s.recv().await; } None => std::future::pending().await } } => {}
    }
}

async fn serve() -> Result<(), String> {
    let app = Arc::new(app(POOL_SIZE)?);
    auth::init(&app).await.map_err(|e| e.detail)?;
    ensure_stage_column(&app).await?;
    if let Err(why) = recompute_if_stale(&app).await {
        // без базы сервер всё равно поднимается: запросы ответят ошибкой, пока она не появится
        tracing::warn!("состояние обращений при запуске не проверено: {why}");
    }
    // округа за инспекторами: при первом запуске на загруженной базе; готовое закрепление не трогаем
    match seed_districts(&app, false, None).await {
        Ok(Some(table)) => tracing::info!("округа закреплены за инспекторами:\n{table}"),
        Ok(None) => {}
        Err(why) => tracing::warn!("округа за инспекторами не закреплены: {why}"),
    }
    let address = format!("{}:{}", app.settings.host(), app.settings.port()?);
    let listener = tokio::net::TcpListener::bind(&address)
        .await
        .map_err(|e| format!("адрес {address} занят или недоступен: {e}"))?;
    let dist = app.settings.web_dist();
    if dist.join("index.html").is_file() {
        tracing::info!(
            "сервер слушает http://{address}, интерфейс из {}",
            dist.display()
        );
    } else {
        tracing::info!(
            "сервер слушает http://{address}; интерфейс не собран ({} нет)",
            dist.display()
        );
    }
    axum::serve(listener, router(app))
        .with_graceful_shutdown(shutdown())
        .await
        .map_err(|e| format!("сервер остановлен с ошибкой: {e}"))
}

async fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        None | Some("serve") if args.len() <= 1 => serve().await,
        Some("auth-user") => auth::create_user(&app(1)?, &args[1..]).await,
        Some("worker") => {
            let flags = &args[1..];
            if let Some(unknown) = flags
                .iter()
                .find(|f| !matches!(f.as_str(), "--dry-run" | "--once"))
            {
                return Err(format!("worker: неизвестный параметр {unknown}\n\n{USAGE}"));
            }
            let has = |flag: &str| flags.iter().any(|f| f == flag);
            // обработчик берёт задания по одному: второе соединение ему не нужно
            worker::run(&app(1)?, has("--dry-run"), has("--once")).await
        }
        Some("recompute") if args.len() == 1 => {
            let started = Instant::now();
            let app = app(1)?;
            ensure_stage_column(&app).await?;
            let n = recompute_all(&app).await?;
            println!(
                "пересчитано обращений: {n}, за {} мс",
                started.elapsed().as_millis()
            );
            Ok(())
        }
        Some("districts") => {
            // inspector districts [--force] [--city N]
            let mut force = false;
            let mut city = None;
            let mut flags = args[1..].iter();
            while let Some(flag) = flags.next() {
                match flag.as_str() {
                    "--force" => force = true,
                    "--city" => {
                        let n = flags.next().and_then(|n| n.parse::<usize>().ok());
                        city = Some(n.filter(|&n| n >= 1).ok_or("districts: после --city нужно число инспекторов для Калининграда")?);
                        force = true;
                    }
                    other => return Err(format!("districts: неизвестный параметр {other}\n\n{USAGE}")),
                }
            }
            match seed_districts(&app(1)?, force, city).await? {
                Some(table) => println!("округа закреплены за инспекторами:\n{table}"),
                None => println!("округа уже закреплены; заново — `inspector districts --force`"),
            }
            Ok(())
        }
        Some("rebalance") if args[1..].iter().all(|f| f == "--dry-run") && args.len() <= 2 => {
            let dry = args.len() == 2;
            let app = app(1)?;
            let failed = |e: error::ApiError| e.detail;
            // округа за инспекторами нужны для раздачи: на только что загруженной базе их закрепляем сами
            if !dry && let Some(table) = seed_districts(&app, false, None).await? {
                println!("округа закреплены за инспекторами:\n{table}");
            }
            let mut client = app.pool.get().await.map_err(|e| format!("нет соединения с базой: {e}"))?;
            let tx = client.transaction().await.map_err(|e| e.to_string())?;
            let today = db::today_of(&tx).await.map_err(failed)?;
            let done = territory::rebalance_open(&tx, &app, today, !dry).await.map_err(failed)?;
            tx.commit().await.map_err(|e| e.to_string())?;
            println!(
                "{}открытых обращений {}: у своих осталось {} (назначено контрольное мероприятие), передано {}, без округа в закреплении {}",
                if dry { "(пробный запуск, ничего не записано) " } else { "" },
                done.open, done.kept, done.moved, done.no_district
            );
            println!(
                "у инспектора открытых: было от {} до {}, стало от {} до {}; домов, где обращения ведут двое (у одного назначено КНМ): {}",
                done.before.0, done.before.1, done.after.0, done.after.1, done.split_houses
            );
            println!(
                "демо-предписаний {}: передано другому инспектору {}",
                done.prescriptions, done.prescriptions_moved
            );
            Ok(())
        }
        Some("stages") if args[1..].iter().all(|f| matches!(f.as_str(), "--dry-run" | "--force")) => {
            let has = |flag: &str| args[1..].iter().any(|f| f == flag);
            let app = app(1)?;
            let mut client = app.pool.get().await.map_err(|e| format!("нет соединения с базой: {e}"))?;
            let tx = client.transaction().await.map_err(|e| e.to_string())?;
            let done = stages::distribute(&tx, &app, has("--force")).await.map_err(|e| e.detail)?;
            // пробный запуск считает так же, но не фиксирует транзакцию
            if !has("--dry-run") {
                tx.commit().await.map_err(|e| e.to_string())?;
            }
            match done {
                Some(s) => println!(
                    "{}открытых обращений {}: у инспектора {} (уже были действия, предписание или КНМ) и ещё {} (каждое пятое по приоритету), у администратора {}",
                    if has("--dry-run") { "(пробный запуск, ничего не записано) " } else { "" },
                    s.open, s.with_actions, s.kept, s.admin
                ),
                None => println!("этапы уже расставлены (у инспекторов есть обращения); заново — `inspector stages --force`"),
            }
            Ok(())
        }
        Some("inbox-demo") if args.len() == 1 => {
            let app = app(1)?;
            let mut client = app.pool.get().await.map_err(|e| format!("нет соединения с базой: {e}"))?;
            let tx = client.transaction().await.map_err(|e| e.to_string())?;
            let already: i64 = db::one(&tx, "select count(*) as n from events where payload->>'demo' = 'true' and payload->>'by' = 'demo.manager'", &[])
                .await
                .map_err(|e| e.detail)?
                .try_get("n")
                .map_err(|e| e.to_string())?;
            if already > 0 {
                println!("движение во «Входящих» уже добавлено ({already} записей журнала)");
                return Ok(());
            }
            let written = demo::seed_inbox(&tx, &app).await?;
            tx.commit().await.map_err(|e| e.to_string())?;
            println!("записей журнала у администратора: {written}");
            Ok(())
        }
        Some("demo") if args.len() == 1 => {
            let app = app(1)?;
            let mut client = app.pool.get().await.map_err(|e| format!("нет соединения с базой: {e}"))?;
            let tx = client.transaction().await.map_err(|e| e.to_string())?;
            stages::ensure_column(&tx).await.map_err(|e| e.detail)?;
            // демо выбирает обращения по приоритету, а он зависит от этапа: начинаем с одинакового состояния
            stages::reset(&tx, &app).await.map_err(|e| e.detail)?;
            // цепочки «КНМ → предписание → проверка» у Инспектора 1 и 2 берут обращения раньше основного демо, пока
            // у инспекторов есть обращения без действий; повторно ничего не добавляют
            let chains = demo::seed_chains(&tx, &app).await?;
            let done = demo::seed(&tx, &app).await?;
            // после демо-действий обращения с действиями инспектора переходят к нему, остальные — к администратору
            let staged = stages::distribute(&tx, &app, true).await.map_err(|e| e.detail)?;
            let inbox = demo::seed_inbox(&tx, &app).await?;
            tx.commit().await.map_err(|e| e.to_string())?;
            println!(
                "демо-действия добавлены: {} записей журнала у {} специалистов, закрыто обращений: {}, перенесено выездов: {}",
                done.events, done.inspectors, done.closed, done.moved_visits
            );
            if let Some(s) = staged {
                println!("этапы: у инспектора {}, у администратора {}; записей журнала у администратора: {inbox}", s.with_actions + s.kept, s.admin);
            }
            if chains.appeals > 0 {
                println!("цепочки КНМ и предписаний: {} обращений, {} записей журнала", chains.appeals, chains.events);
            } else {
                println!("цепочки КНМ и предписаний уже добавлены или нет подходящих обращений");
            }
            Ok(())
        }
        Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(format!("непонятная команда: {}\n\n{USAGE}", args.join(" "))),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_target(false)
        .with_max_level(tracing::Level::INFO)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
