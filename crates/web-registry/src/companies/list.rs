//! Список управляющих компаний: поиск по названию или ИНН, без запроса — самые крупные.
use crate::common::{COMPANIES, RatingCell, SearchField, dash, filled, use_list_query};
use inspector_web_ui::prelude::*;

const LIMIT: u32 = 30;

/// Ответ поиска вместе с запросом, на который он пришёл: пока грузится новый, прежний не выдаём за него.
#[derive(Clone, PartialEq)]
struct Found {
    query: String,
    items: Vec<dto::CompanyBrief>,
}

#[component]
pub fn CompaniesPage() -> impl IntoView {
    set_crumbs(|| vec![Crumb::here("Управляющие компании")]);
    let query = use_list_query();
    let found = use_query(
        move || query.get(),
        |q| async move {
            let ask = dto::CompanySearchQuery { search: q.clone(), limit: Some(LIMIT) };
            let items = api::get_with::<Vec<dto::CompanyBrief>, _>("/api/companies", &ask).await?;
            Ok(Found { query: q, items })
        },
    );
    view! {
        <main class="page">
            <div class="page__head">
                <div>
                    <h1 class="page__title">"Управляющие компании"</h1>
                    <p class="page__sub">"Рейтинг — из мониторинга Народного фронта и министерства"</p>
                </div>
            </div>
            <SearchField path=routes::COMPANIES query=query label="Поиск компании по названию или ИНН"
                placeholder="Название или ИНН, например: Дом Плюс или 3908606987"/>
            {move || {
                let q = query.get();
                match (found.data.get(), found.error.get()) {
                    (Some(f), _) if f.query == q => view! { <FoundCard found=f stale=false/> }.into_any(),
                    (_, Some(e)) if !found.loading.get() => view! { <ErrorBox message=e.message/> }.into_any(),
                    // прежний ответ остаётся на месте, пока идёт новый поиск
                    (Some(f), _) if !f.items.is_empty() => view! { <FoundCard found=f stale=true/> }.into_any(),
                    _ => view! { <Loading/> }.into_any(),
                }
            }}
        </main>
    }
}

#[component]
fn FoundCard(found: Found, stale: bool) -> impl IntoView {
    let Found { query, items } = found;
    if items.is_empty() {
        let text = if query.is_empty() {
            "В справочнике пока нет ни одной управляющей компании.".to_string()
        } else {
            format!("По запросу «{query}» компаний не нашлось. Проверьте название или введите ИНН.")
        };
        return view! { <section class="card"><EmptyState>{text}</EmptyState></section> }.into_any();
    }
    let full = items.len() as u32 >= LIMIT;
    let (title, note) = match (query.is_empty(), full) {
        (true, true) => ("Самые крупные".to_string(), format!("первые {LIMIT} по числу домов — остальные найдутся поиском")),
        (true, false) => ("Все компании".to_string(), format::count(items.len() as i64, COMPANIES)),
        (false, true) => (format!("По запросу «{query}»"), format!("первые {LIMIT} — уточните запрос, чтобы увидеть остальные")),
        (false, false) => (format!("По запросу «{query}»"), format::count(items.len() as i64, COMPANIES)),
    };
    let here = routes::here();
    view! {
        <section class="card" class:is-stale=stale>
            <div class="card__head"><h2 class="card__title">{title}</h2><span class="card__note">{note}</span></div>
            <div class="reg-table">
                <table class="table reg-table--go">
                    <thead><tr><th>"Название"</th><th>"Территория"</th><th class="r">"Домов"</th><th>"Рейтинг"</th><th>"Почта"</th></tr></thead>
                    <tbody>
                        {items.into_iter().map(|c| {
                            let href = routes::company(&c.inn);
                            view! {
                            <tr>
                                <td>
                                    <A href=move || routes::with_back(&href, &here.get()) attr:class="reg-go">{format::company_short(&c.name)}</A>
                                    <div class="reg-sub">"ИНН "{c.inn}</div>
                                </td>
                                <td class="secondary">{filled(&c.territory).map(IntoAny::into_any).unwrap_or_else(dash)}</td>
                                <td class="r">{c.houses_count.map(|n| format::number(n.into()).into_any()).unwrap_or_else(dash)}</td>
                                <td><RatingCell score=c.rating_score/></td>
                                <td class="secondary">{match filled(&c.email) {
                                    Some(email) => email.into_any(),
                                    None => view! { <span class="muted">"не указана"</span> }.into_any(),
                                }}</td>
                            </tr>
                            }
                        }).collect_view()}
                    </tbody>
                </table>
            </div>
        </section>
    }
    .into_any()
}
