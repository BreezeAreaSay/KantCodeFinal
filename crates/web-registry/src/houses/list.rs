//! Список домов: поиск по адресу, а пока он пуст — дома, где за 90 дней писали разные жильцы.
use crate::common::{SearchField, dash, filled, quotes, use_list_query};
use inspector_web_ui::prelude::*;

/// С какой длины запроса начинается поиск.
const MIN_CHARS: usize = 3;
const HOT_LIMIT: u32 = 30;
const SEARCH_LIMIT: u32 = 30;

/// Ответ поиска вместе с запросом, на который он пришёл: пока грузится новый, прежний не выдаём за него.
#[derive(Clone, PartialEq)]
struct Found {
    query: String,
    items: Vec<dto::HouseSearchItem>,
}

fn long_enough(query: &str) -> bool {
    query.chars().count() >= MIN_CHARS
}

#[component]
pub fn HousesPage() -> impl IntoView {
    set_crumbs(|| vec![Crumb::here("Дома")]);
    let query = use_list_query();
    let searching = Memo::new(move |_| query.with(|q| long_enough(q)));
    let hot = use_query(
        || (),
        |_| async { api::get_with::<Vec<dto::HotHouseRow>, _>("/api/houses/hot", &dto::HotHousesQuery { limit: Some(HOT_LIMIT) }).await },
    );
    let found = use_query(
        move || query.get(),
        |q| async move {
            if !long_enough(&q) {
                return Ok(Found { query: q, items: Vec::new() });
            }
            let ask = dto::HouseSearchQuery { search: q.clone(), limit: Some(SEARCH_LIMIT) };
            let items = api::get_with::<Vec<dto::HouseSearchItem>, _>("/api/houses", &ask).await?;
            Ok(Found { query: q, items })
        },
    );
    view! {
        <main class="page">
            <div class="page__head">
                <div>
                    <h1 class="page__title">"Дома"</h1>
                    <p class="page__sub">"Найдите дом по адресу или начните с тех, где жалуются разные жильцы"</p>
                </div>
            </div>
            <SearchField path=routes::HOUSES query=query label="Поиск дома по адресу" placeholder="Улица и номер дома, например: Киевская 103"
                min_chars=MIN_CHARS hint="Поиск начнётся с трёх символов"/>
            {move || if searching.get() {
                let q = query.get();
                match (found.data.get(), found.error.get()) {
                    (Some(f), _) if f.query == q => view! { <FoundCard found=f stale=false/> }.into_any(),
                    (_, Some(e)) if !found.loading.get() => view! { <ErrorBox message=e.message/> }.into_any(),
                    // прежний ответ остаётся на месте, пока идёт новый поиск
                    (Some(f), _) if !f.items.is_empty() => view! { <FoundCard found=f stale=true/> }.into_any(),
                    _ => view! { <Loading text="Ищем дом…"/> }.into_any(),
                }
            } else {
                match (hot.data.get(), hot.error.get()) {
                    (Some(rows), _) => view! { <HotCard rows=rows/> }.into_any(),
                    (None, Some(e)) => view! { <ErrorBox message=e.message/> }.into_any(),
                    _ => view! { <Loading/> }.into_any(),
                }
            }}
        </main>
    }
}

/// «Где жалуются разные жильцы»: сначала дома, где писало больше разных людей.
#[component]
fn HotCard(rows: Vec<dto::HotHouseRow>) -> impl IntoView {
    if rows.is_empty() {
        return view! {
            <section class="card"><EmptyState>"За 90 дней нет домов, где писали бы разные жильцы. Найдите дом по адресу — поле выше."</EmptyState></section>
        }
        .into_any();
    }
    let here = routes::here();
    view! {
        <section class="card">
            <div class="card__head">
                <h2 class="card__title">"Где жалуются разные жильцы"</h2>
                <span class="card__note">"за 90 дней · сначала дома, где писало больше разных людей"</span>
            </div>
            <div class="reg-table">
                <table class="table reg-table--go">
                    <thead><tr>
                        <th>"Адрес"</th><th>"Управляющая компания"</th><th class="r">"Жильцов"</th><th class="r">"Обращений"</th>
                        <th class="r">"Открыто"</th><th class="r">"Последнее обращение"</th>
                    </tr></thead>
                    <tbody>
                        {rows.into_iter().map(|h| view! {
                            <tr>
                                <td><A href=move || routes::with_back(&routes::house(h.house_id), &here.get()) attr:class="reg-go">{format::address_short(&h.address)}</A></td>
                                <td>{match (h.uk_inn, h.uk_name) {
                                    (Some(inn), Some(name)) => view! { <A href=move || routes::with_back(&routes::company(&inn), &here.get()) attr:class="reg-link">{format::company_short(&name)}</A> }.into_any(),
                                    (None, Some(name)) => view! { <span class="secondary">{format::company_short(&name)}</span> }.into_any(),
                                    _ => view! { <span class="muted">"не найдена"</span> }.into_any(),
                                }}</td>
                                <td class="r"><b>{format::number(h.applicants_90d)}</b></td>
                                <td class="r">{format::number(h.appeals_90d)}</td>
                                <td class="r">{if h.open > 0 { format::number(h.open).into_any() } else { dash() }}</td>
                                <td class="r secondary nowrap">{format::date_words(h.last_received)}</td>
                            </tr>
                        }).collect_view()}
                    </tbody>
                </table>
            </div>
        </section>
    }
    .into_any()
}

/// Что нашлось по адресу.
#[component]
fn FoundCard(found: Found, stale: bool) -> impl IntoView {
    let Found { query, items } = found;
    if items.is_empty() {
        return view! {
            <section class="card">
                <EmptyState>
                    {format!("По адресу «{query}» домов не нашлось. Проверьте улицу и номер дома: искать можно и так, как дом пишут в обращениях.")}
                </EmptyState>
            </section>
        }
        .into_any();
    }
    let n = items.len();
    let note = if n as u32 >= SEARCH_LIMIT {
        format!("первые {SEARCH_LIMIT} — уточните адрес, чтобы увидеть остальные")
    } else {
        format::count(n as i64, format::HOUSES)
    };
    let here = routes::here();
    view! {
        <section class="card" class:is-stale=stale>
            <div class="card__head">
                <h2 class="card__title">{format!("По адресу «{query}»")}</h2>
                <span class="card__note">{note}</span>
            </div>
            <div class="reg-table">
                <table class="table reg-table--go">
                    <thead><tr><th>"Адрес"</th><th>"Территория"</th><th>"Управляющая компания"</th></tr></thead>
                    <tbody>
                        {items.into_iter().map(|h| view! {
                            <tr>
                                <td><A href=move || routes::with_back(&routes::house(h.id), &here.get()) attr:class="reg-go">{format::address_short(&h.address)}</A></td>
                                <td class="secondary">{match filled(&h.territory) {
                                    Some(t) => quotes(&t).into_any(),
                                    None => dash(),
                                }}</td>
                                <td class="secondary">{match filled(&h.uk_name) {
                                    Some(name) => format::company_short(&name).into_any(),
                                    None => view! { <span class="muted">"не найдена"</span> }.into_any(),
                                }}</td>
                            </tr>
                        }).collect_view()}
                    </tbody>
                </table>
            </div>
        </section>
    }
    .into_any()
}
