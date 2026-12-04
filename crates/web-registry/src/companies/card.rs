//! Карточка управляющей компании: беда в одном доме или во всей компании.
use crate::common::{Missing, Monthly, PrescriptionState, filled, quotes, rating_level};
use chrono::Datelike;
use inspector_web_ui::prelude::*;
use leptos_router::hooks::use_params_map;

#[component]
pub fn CompanyPage() -> impl IntoView {
    let params = use_params_map();
    let inn = Memo::new(move |_| params.read().get("inn").unwrap_or_default());
    let company = use_query(
        move || inn.get(),
        |inn| async move {
            if inn.is_empty() || !inn.chars().all(|c| c.is_ascii_digit()) {
                return Err(ApiError { status: 404, message: "Организация не найдена: в адресе страницы нет её ИНН".to_string() });
            }
            api::get::<dto::CompanyDetail>(&format!("/api/companies/{inn}")).await
        },
    );
    // при переходе к другой компании прежнюю не показываем под новым адресом
    let current = Memo::new(move |_| company.data.get().filter(|c| c.inn == inn.get()));
    set_crumbs(move || {
        let mut path = vec![Crumb::link("Управляющие компании", routes::COMPANIES)];
        if let Some(name) = current.with(|c| c.as_ref().map(|c| format::company_short(&c.name))) {
            path.push(Crumb::here(name));
        }
        path
    });
    view! {
        <main class="page">
            {move || match (current.get(), company.error.get()) {
                (Some(c), _) => view! { <CompanyCard company=c/> }.into_any(),
                (None, Some(e)) if !company.loading.get() => {
                    view! { <Missing message=e.message back=routes::COMPANIES back_label="Все управляющие компании"/> }.into_any()
                }
                _ => view! { <Loading/> }.into_any(),
            }}
        </main>
    }
}

/// «4,5» — среднее в месяц: одна цифра после запятой, а от десяти — целое.
fn per_month(total: i64, months: f64) -> String {
    let v = total as f64 / months;
    if v >= 10.0 {
        return format::number(v.round() as i64);
    }
    let tenths = (v * 10.0).round() as i64;
    if tenths % 10 == 0 { (tenths / 10).to_string() } else { format!("{},{}", tenths / 10, tenths % 10) }
}

#[component]
fn CompanyCard(company: dto::CompanyDetail) -> impl IntoView {
    let c = company;
    let title = format::company_short(&c.name);
    let full_name = filled(&c.name_full).map(|n| quotes(&n));
    let place = [Some(format!("ИНН {}", c.inn)), filled(&c.territory)].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let quiet = c.monthly.iter().all(|m| m.n == 0) && c.top_houses.is_empty();
    let contacts = Contacts {
        address: filled(&c.legal_address),
        phone: filled(&c.phone),
        email: filled(&c.email),
        site: filled(&c.site),
    };
    view! {
        <div class="page__head">
            <div>
                <h1 class="page__title">{title}</h1>
                {full_name.map(|n| view! { <p class="page__sub">{n}</p> })}
                <p class="page__sub">{place}</p>
            </div>
        </div>
        <div class="stack">
            <Numbers houses=c.houses_count stats=c.stats/>
            <div class="grid grid--2-1 reg-cols">
                <div class="stack">
                    {if quiet {
                        view! { <section class="card"><EmptyState>"За два года по домам компании никто не писал."</EmptyState></section> }.into_any()
                    } else {
                        view! {
                            <section class="card">
                                <div class="card__head"><h2 class="card__title">"Обращения по домам компании"</h2><span class="card__note">"по месяцам за два года"</span></div>
                                <div class="card__body"><Monthly monthly=c.monthly empty="За два года обращений по домам компании не было."/></div>
                            </section>
                            <TopHouses houses=c.top_houses/>
                        }.into_any()
                    }}
                </div>
                <aside class="side" aria-label="О компании">
                    <Rating rating=c.rating/>
                    <ContactsCard contacts=contacts/>
                    <Cases cases=c.cases/>
                    <Prescriptions list=c.prescriptions/>
                </aside>
            </div>
        </div>
    }
}

/// Пять чисел: домов в управлении, домов с обращениями за год, обращений за год и за 90 дней, открыто сейчас.
#[component]
fn Numbers(houses: Option<i32>, stats: dto::CompanyStats) -> impl IntoView {
    let houses_value = houses.map(|n| format::number(n.into())).unwrap_or_else(|| "—".to_string());
    let houses_sub = if houses.is_some() { "по реестру лицензий" } else { "в реестре не указано" };
    let share = houses.filter(|n| *n > 0 && stats.houses_with_appeals > 0).map(|n| {
        let pct = (stats.houses_with_appeals as f64 / f64::from(n) * 100.0).round().clamp(1.0, 100.0) as i64;
        format!("за год · {pct}\u{a0}% домов")
    });
    // среднее в месяц имеет смысл, когда пишут хотя бы раз в месяц
    let pace = |total: i64, months: f64| match total {
        0 => Some("никто не писал".to_string()),
        n if n as f64 >= months => Some(format!("в среднем {} в месяц", per_month(n, months))),
        _ => None,
    };
    let open_sub = if stats.open_now > 0 {
        "в работе у инспекторов"
    } else if stats.appeals_365d > 0 {
        "всё закрыто"
    } else {
        "в работе ничего нет"
    };
    view! {
        <section class="grid reg-kpi5" aria-label="Дома и обращения компании">
            <Stat label="Домов в управлении" value=houses_value sub=houses_sub/>
            <Stat label="Домов с обращениями" value=format::number(stats.houses_with_appeals) sub=share.unwrap_or_else(|| "за год".to_string())/>
            <Stat label="Обращений за год" value=format::number(stats.appeals_365d) sub=pace(stats.appeals_365d, 12.0)/>
            <Stat label="Обращений за 90 дней" value=format::number(stats.appeals_90d) sub=pace(stats.appeals_90d, 3.0)/>
            <Stat label="Открыто сейчас" value=format::number(stats.open_now) sub=open_sub/>
        </section>
    }
}

/// «Дома с наибольшим числом обращений за год».
#[component]
fn TopHouses(houses: Vec<dto::CompanyTopHouse>) -> impl IntoView {
    let here = routes::here();
    if houses.is_empty() {
        return view! { <section class="card"><EmptyState>"За год по домам компании никто не писал."</EmptyState></section> }.into_any();
    }
    view! {
        <section class="card">
            <div class="card__head">
                <h2 class="card__title">"Дома с наибольшим числом обращений за год"</h2>
                <span class="card__note">"жильцов — сколько разных людей писали"</span>
            </div>
            <div class="reg-table">
                <table class="table reg-table--go">
                    <thead><tr><th>"Адрес"</th><th class="r">"Обращений"</th><th class="r">"Жильцов"</th></tr></thead>
                    <tbody>
                        {houses.into_iter().map(|h| view! {
                            <tr>
                                <td><A href=move || routes::with_back(&routes::house(h.id), &here.get()) attr:class="reg-go">{format::address_short(&h.address)}</A></td>
                                <td class="r">{format::number(h.n)}</td>
                                <td class="r">{format::number(h.applicants)}</td>
                            </tr>
                        }).collect_view()}
                    </tbody>
                </table>
            </div>
        </section>
    }
    .into_any()
}

/// «Рейтинг»: уровень плашкой, рядом число и место, ниже источник.
#[component]
fn Rating(rating: Option<dto::CompanyRating>) -> impl IntoView {
    let body = match rating {
        Some(r) => {
            let (word, class) = rating_level(r.score);
            let place = r.rank.map(|rank| format!("место {rank} из {}", r.of));
            view! {
                <div class="reg-score"><span class="reg-score__value">{r.score}</span><span class="reg-score__of">"из 100"</span><span class=class>{word}</span></div>
                {place.map(|p| view! { <p class="reg-text">{p}</p> })}
                <p class="reg-note">"Источник: "{r.source}</p>
            }
            .into_any()
        }
        None => view! { <p class="reg-text">"В рейтинге компании нет: в мониторинг управляющих организаций она не попала."</p> }.into_any(),
    };
    view! { <div class="card"><div class="card__body"><h3>"Рейтинг"</h3>{body}</div></div> }
}

#[derive(Clone)]
struct Contacts {
    address: Option<String>,
    phone: Option<String>,
    email: Option<String>,
    site: Option<String>,
}

/// Адрес сайта для ссылки и для показа: `http://yklr.ru/` → `yklr.ru`.
fn site_link(site: &str) -> (String, String) {
    let lower = site.to_lowercase();
    let href = if lower.starts_with("http://") || lower.starts_with("https://") { site.to_string() } else { format!("http://{site}") };
    let shown = site.trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_string();
    (href, shown)
}

/// «Контакты»: показываем то, что есть в реестре; чего нет — одной строкой, без пустых полей.
#[component]
fn ContactsCard(contacts: Contacts) -> impl IntoView {
    let Contacts { address, phone, email, site } = contacts;
    let missing: Vec<&str> = [(address.is_none(), "адрес"), (phone.is_none(), "телефон"), (email.is_none(), "почта"), (site.is_none(), "сайт")]
        .into_iter()
        .filter_map(|(absent, name)| absent.then_some(name))
        .collect();
    let body = if missing.len() == 4 {
        view! { <p class="reg-text">"В реестре нет ни адреса, ни телефона, ни почты этой организации."</p> }.into_any()
    } else {
        view! {
            <dl class="kv reg-kv">
                {address.map(|v| view! { <dt>"Адрес"</dt><dd>{v}</dd> })}
                {phone.map(|v| view! { <dt>"Телефон"</dt><dd>{v}</dd> })}
                {email.map(|v| view! { <dt>"Почта"</dt><dd>{v}</dd> })}
                {site.map(|v| {
                    let (href, shown) = site_link(&v);
                    view! { <dt>"Сайт"</dt><dd><a class="reg-ext" href=href target="_blank" rel="noreferrer">{shown}<Icon name="external-link" class="icon--s"/></a></dd> }
                })}
            </dl>
            {(!missing.is_empty()).then(|| view! { <p class="reg-note">{format!("Не указано: {}", missing.join(", "))}</p> })}
        }
        .into_any()
    };
    view! { <div class="card"><div class="card__body"><h3>"Контакты"</h3>{body}</div></div> }
}

/// «Дела жилищного надзора за год»: сколько дел, сколько из них за неисполнение предписания, штрафы.
#[component]
fn Cases(cases: dto::CompanyCases) -> impl IntoView {
    let app = use_app();
    let year = move || app.today().map(|t| format!(" за {} год", t.year()));
    let body = if cases.n == 0 {
        view! { <p class="reg-text">"Дел об административных правонарушениях по компании в реестре нет."</p> }.into_any()
    } else {
        view! {
            <dl class="reg-facts">
                <dt>"Дел"</dt><dd>{format::number(cases.n)}</dd>
                <dt>"из них за неисполнение предписания"</dt><dd>{format::number(cases.not_fulfilled)}</dd>
                <dt>"Штрафов назначено"</dt><dd>{format::money(cases.fines)}</dd>
                <dt>"Штрафов оплачено"</dt><dd>{format::money(cases.paid)}</dd>
            </dl>
        }
        .into_any()
    };
    view! { <div class="card"><div class="card__body"><h3>"Дела жилищного надзора"{year}</h3>{body}</div></div> }
}

/// «Предписания» по статусам. Предписания в прототипе выдуманы, поэтому весь блок с пометкой «демо».
#[component]
fn Prescriptions(list: Vec<dto::PrescriptionStatusCount>) -> impl IntoView {
    let body = if list.is_empty() {
        view! { <p class="reg-text">"Предписаний по компании нет."</p> }.into_any()
    } else {
        view! {
            <dl class="reg-facts">
                {list.into_iter().map(|p| view! { <dt><PrescriptionState status=p.status/></dt><dd>{format::number(p.n)}</dd> }).collect_view()}
            </dl>
        }
        .into_any()
    };
    view! { <div class="card"><div class="card__body"><h3 class="hstack">"Предписания"<DemoTag/></h3>{body}</div></div> }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_links() {
        assert_eq!(per_month(54, 12.0), "4,5");
        assert_eq!(per_month(36, 12.0), "3");
        assert_eq!(per_month(725, 12.0), "60");
        assert_eq!(per_month(1, 12.0), "0,1");
        assert_eq!(site_link("http://yklr.ru/"), ("http://yklr.ru/".to_string(), "yklr.ru".to_string()));
        assert_eq!(site_link("dom.example"), ("http://dom.example".to_string(), "dom.example".to_string()));
    }
}
