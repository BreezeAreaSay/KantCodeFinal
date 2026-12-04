use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use axum::extract::{Query, Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use inspector_dto::{Account, LoginBody, Role, Session};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use url::Url;
use uuid::Uuid;

use crate::app::{App, AppState};
use crate::error::{ApiError, ApiResult};

const DEMO_PASSWORD: &str = "inspector-demo";
const COOKIE: &str = "inspector_session";
const ESIA_COOKIE: &str = "inspector_esia";

fn demo(app: &App) -> bool {
    app.settings.get("AUTH_DEMO") == "1"
}

fn esia_url(app: &App) -> Option<Url> {
    let url = Url::parse(app.settings.get("ESIA_GATEWAY_URL")).ok()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && app.settings.get("ESIA_GATEWAY_SECRET").len() >= 32)
        .then_some(url)
}

fn unauthenticated() -> ApiError {
    ApiError::new(StatusCode::UNAUTHORIZED, "Войдите в рабочее пространство")
}

fn forbidden() -> ApiError {
    ApiError::new(StatusCode::FORBIDDEN, "У вашей роли нет доступа к этому разделу")
}

fn account(row: &tokio_postgres::Row) -> ApiResult<Account> {
    let role: String = row.try_get("role")?;
    Ok(Account {
        login: row.try_get("login")?,
        name: row.try_get("name")?,
        role: role.parse().map_err(|_| ApiError::internal("Неизвестная роль"))?,
        inspector_id: row.try_get("inspector_id")?,
    })
}

fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let salt = SaltString::encode_b64(Uuid::new_v4().as_bytes())?;
    Ok(Argon2::default().hash_password(password.as_bytes(), &salt)?.to_string())
}

pub async fn init(app: &App) -> ApiResult<()> {
    let mut db = app.pool.get().await?;
    let tx = db.transaction().await?;
    tx.batch_execute("select pg_advisory_xact_lock(1095419220)").await?;
    tx.batch_execute(include_str!("../../../db/auth.sql")).await?;
    if demo(app) {
        let hash = hash_password(DEMO_PASSWORD)
            .map_err(|_| ApiError::internal("Ошибка подготовки тестового пароля"))?;
        tx.execute(
            "insert into auth_accounts (login, name, password_hash, role, inspector_id, demo)
             select 'demo.inspector' || id, name, $1, 'inspector', id, true from inspectors
             on conflict (login) do nothing",
            &[&hash],
        ).await?;
        tx.execute(
            "insert into auth_accounts (login, name, password_hash, role, demo)
             values ('demo.manager', 'Администратор отдела', $1, 'manager', true)
             on conflict (login) do update set name = excluded.name where auth_accounts.demo",
            &[&hash],
        ).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn create_user(app: &App, args: &[String]) -> Result<(), String> {
    let [login, role, name, inspector, subject] = args else {
        return Err("Использование: inspector auth-user ЛОГИН РОЛЬ ИМЯ ID_ИЛИ_- ЕСИА_SUB_ИЛИ_-".into());
    };
    let role: Role = role.parse().map_err(|_| "Роль: inspector или manager")?;
    let inspector_id = if inspector == "-" { None } else {
        Some(inspector.parse::<i32>().map_err(|_| "Некорректный ID инспектора")?)
    };
    if login.is_empty() || login.starts_with("demo.") || login.len() > 96
        || !login.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        || (role == Role::Inspector) != inspector_id.is_some() || name.trim().is_empty()
    {
        return Err("Проверьте логин, имя и соответствие роли ID инспектора".into());
    }
    let subject = (subject != "-").then_some(subject.as_str()).filter(|s| !s.is_empty());
    let password = std::env::var("AUTH_NEW_PASSWORD").unwrap_or_default();
    if (!password.is_empty() && !(12..=256).contains(&password.len()))
        || (password.is_empty() && subject.is_none())
    {
        return Err("Задайте AUTH_NEW_PASSWORD (12–256 байт) или привязку к ЕСИА".into());
    }
    init(app).await.map_err(|e| e.detail)?;
    let db = app.pool.get().await.map_err(|e| e.to_string())?;
    if let Some(id) = inspector_id
        && db.query_opt("select id from inspectors where id=$1", &[&id]).await
            .map_err(|e| e.to_string())?.is_none()
    {
        return Err("Инспектор с таким ID отсутствует".into());
    }
    let hash = (!password.is_empty()).then(|| hash_password(&password)).transpose().map_err(|e| e.to_string())?;
    db.execute(
        "insert into auth_accounts (login, role, name, inspector_id, esia_subject, password_hash)
         values ($1,$2,$3,$4,$5,$6)",
        &[login, &role.as_str(), name, &inspector_id, &subject, &hash],
    ).await.map_err(|e| e.to_string())?;
    Ok(())
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<Uuid> {
    headers.get_all(header::COOKIE).iter().filter_map(|h| h.to_str().ok())
        .flat_map(|h| h.split(';'))
        .filter_map(|part| part.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then(|| Uuid::parse_str(value).ok()).flatten())
}

fn token_hash(token: Uuid) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

fn set_cookie(app: &App, name: &str, value: &str, age: i64) -> String {
    let secure = if app.settings.get("AUTH_LOCAL_HTTP") == "1" { "" } else { "; Secure" };
    format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={age}{secure}")
}

async fn current(app: &App, headers: &HeaderMap) -> ApiResult<Option<Account>> {
    let Some(token) = cookie(headers, COOKIE) else { return Ok(None) };
    let db = app.pool.get().await?;
    db.query_opt(
        "select a.login, a.name, a.role, a.inspector_id
         from auth_sessions s join auth_accounts a on a.login=s.login
         where s.token_hash=$1 and s.expires_at>now() and (not a.demo or $2)
           and (a.inspector_id is null or exists(select 1 from inspectors i where i.id=a.inspector_id))",
        &[&token_hash(token), &demo(app)],
    ).await?.as_ref().map(account).transpose()
}

fn verify_source(headers: &HeaderMap) -> ApiResult<()> {
    if matches!(headers.get("sec-fetch-site").and_then(|h| h.to_str().ok()), Some("cross-site" | "same-site")) {
        return Err(forbidden());
    }
    Ok(())
}

pub async fn authorize(State(app): State<AppState>, mut request: Request, next: Next) -> ApiResult<Response> {
    let account = current(&app, request.headers()).await?.ok_or_else(unauthenticated)?;
    let path = request.uri().path();
    let reading = matches!(*request.method(), Method::GET | Method::HEAD);
    let allowed = if path.starts_with("/api/load") || path.starts_with("/api/management") || path.starts_with("/api/inbox") {
        account.role == Role::Manager
    } else if path.ends_with("/draft") {
        // черновик письма ничего не сохраняет: он нужен и администратору во «Входящих»
        true
    } else {
        reading || account.role == Role::Inspector
    };
    if !allowed {
        return Err(forbidden());
    }
    if !reading {
        verify_source(request.headers())?;
    }
    request.extensions_mut().insert(account);
    let mut response = next.run(request).await;
    response.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    Ok(response)
}

pub async fn session(State(app): State<AppState>, headers: HeaderMap) -> ApiResult<impl IntoResponse> {
    let profile = current(&app, &headers).await?;
    let demo = demo(&app) && profile.is_none();
    let demo_accounts = if demo {
        let db = app.pool.get().await?;
        db.query(
            "select login,name,role,inspector_id from auth_accounts a where demo
             and (inspector_id is null or exists(select 1 from inspectors i where i.id=a.inspector_id))
             order by inspector_id nulls first, role desc",
            &[],
        ).await?.iter().map(account).collect::<ApiResult<_>>()?
    } else {
        Vec::new()
    };
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(Session {
        account: profile,
        demo_accounts,
        demo_password: demo.then(|| DEMO_PASSWORD.to_string()),
        esia: esia_url(&app).is_some(),
    })))
}

async fn establish(app: &App, profile: &Account, headers: &HeaderMap) -> ApiResult<String> {
    let mut db = app.pool.get().await?;
    let tx = db.transaction().await?;
    if let Some(token) = cookie(headers, COOKIE) {
        tx.execute("delete from auth_sessions where token_hash=$1", &[&token_hash(token)]).await?;
    }
    tx.execute("delete from auth_sessions where expires_at<=now()", &[]).await?;
    let token = Uuid::new_v4();
    tx.execute(
        "insert into auth_sessions (token_hash, login, expires_at) values ($1,$2,now()+interval '8 hours')",
        &[&token_hash(token), &profile.login],
    ).await?;
    tx.commit().await?;
    Ok(set_cookie(app, COOKIE, &token.to_string(), 8 * 60 * 60))
}

pub async fn login(State(app): State<AppState>, headers: HeaderMap, Json(body): Json<LoginBody>) -> ApiResult<impl IntoResponse> {
    verify_source(&headers)?;
    let invalid = || ApiError::new(StatusCode::UNAUTHORIZED, "Проверьте логин и пароль");
    let login = body.login.trim();
    if login.is_empty() || login.len() > 96 || body.password.is_empty() || body.password.len() > 256 {
        return Err(invalid());
    }
    let db = app.pool.get().await?;
    let row = db.query_opt(
        "update auth_accounts a set
            login_attempts=case when login_window<=now()-interval '10 minutes' then 1 else login_attempts+1 end,
            login_window=case when login_window<=now()-interval '10 minutes' then now() else login_window end
         where login=$1 and password_hash is not null and (not demo or $2)
           and (login_attempts<8 or login_window<=now()-interval '10 minutes')
           and (inspector_id is null or exists(select 1 from inspectors i where i.id=a.inspector_id))
         returning login,name,role,inspector_id,password_hash",
        &[&login, &demo(&app)],
    ).await?.ok_or_else(invalid)?;
    let hash: String = row.try_get("password_hash")?;
    let valid = tokio::task::spawn_blocking(move || {
        PasswordHash::new(&hash).is_ok_and(|hash| Argon2::default().verify_password(body.password.as_bytes(), &hash).is_ok())
    }).await.map_err(|_| ApiError::internal("Ошибка проверки пароля"))?;
    if !valid {
        return Err(invalid());
    }
    let profile = account(&row)?;
    db.execute("update auth_accounts set login_attempts=0 where login=$1", &[&profile.login]).await?;
    drop(db);
    let cookie = establish(&app, &profile, &headers).await?;
    Ok(([(header::SET_COOKIE, cookie), (header::CACHE_CONTROL, "no-store".into())], Json(profile)))
}

pub async fn logout(State(app): State<AppState>, headers: HeaderMap) -> ApiResult<impl IntoResponse> {
    verify_source(&headers)?;
    if let Some(token) = cookie(&headers, COOKIE) {
        let db = app.pool.get().await?;
        db.execute("delete from auth_sessions where token_hash=$1", &[&token_hash(token)]).await?;
    }
    Ok(([(header::SET_COOKIE, set_cookie(&app, COOKIE, "", 0)), (header::CACHE_CONTROL, "no-store".into())], Json(())))
}

pub async fn esia_start(State(app): State<AppState>) -> ApiResult<impl IntoResponse> {
    let mut url = esia_url(&app).ok_or_else(|| ApiError::not_found("Госуслуги пока не подключены"))?;
    let token = Uuid::new_v4();
    let db = app.pool.get().await?;
    db.execute("delete from auth_esia_states where expires_at<=now()", &[]).await?;
    db.execute(
        "insert into auth_esia_states (token_hash,expires_at) values ($1,now()+interval '5 minutes')",
        &[&token_hash(token)],
    ).await?;
    let state = token.to_string();
    url.query_pairs_mut().append_pair("app_state", &state);
    Ok(([(header::SET_COOKIE, set_cookie(&app, ESIA_COOKIE, &state, 300)), (header::CACHE_CONTROL, "no-store".into())],
        Redirect::to(url.as_str())))
}

#[derive(serde::Deserialize)]
pub struct EsiaCallback {
    app_state: String,
}

pub async fn esia_complete(
    State(app): State<AppState>, headers: HeaderMap, Query(query): Query<EsiaCallback>,
) -> ApiResult<Response> {
    if esia_url(&app).is_none() {
        return Err(ApiError::not_found("Госуслуги пока не подключены"));
    }
    let key = headers.get("x-inspector-esia-key").map_or(&[][..], |v| v.as_bytes());
    let state = Uuid::parse_str(&query.app_state).map_err(|_| forbidden())?;
    if !bool::from(key.ct_eq(app.settings.get("ESIA_GATEWAY_SECRET").as_bytes()))
        || cookie(&headers, ESIA_COOKIE) != Some(state)
    {
        return Err(forbidden());
    }
    let subject = headers.get("x-inspector-esia-sub").and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty() && s.len() <= 256).ok_or_else(forbidden)?;
    let db = app.pool.get().await?;
    if db.execute(
        "delete from auth_esia_states where token_hash=$1 and expires_at>now()",
        &[&token_hash(state)],
    ).await? != 1
    {
        return Err(forbidden());
    }
    let row = db.query_opt(
        "select login,name,role,inspector_id from auth_accounts a where esia_subject=$1 and not demo
         and (inspector_id is null or exists(select 1 from inspectors i where i.id=a.inspector_id))",
        &[&subject],
    ).await?.ok_or_else(|| ApiError::new(StatusCode::FORBIDDEN, "Сотруднику не назначена учётная запись"))?;
    drop(db);
    let profile = account(&row)?;
    let session = establish(&app, &profile, &headers).await?;
    let remove_state = set_cookie(&app, ESIA_COOKIE, "", 0);
    let mut response = Redirect::to("/").into_response();
    for cookie in [session, remove_state] {
        response.headers_mut().append(
            header::SET_COOKIE,
            header::HeaderValue::from_str(&cookie)
                .map_err(|_| ApiError::internal("Не удалось установить cookie"))?,
        );
    }
    response.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    Ok(response)
}
