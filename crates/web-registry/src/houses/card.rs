//! Карточка дома: сколько и кто пишет, кто управляет, что открыто сейчас и что было раньше.
use super::feed::Feed;
use crate::common::{Missing, Monthly, PrescriptionState, date_long, filled, lower_first, quotes, rating_level};
use chrono::NaiveDate;
use inspector_web_ui::prelude::*;
use leptos_router::hooks::use_params_map;

/// Сколько вариантов написания адреса видно сразу.
const ALIASES_FIRST: usize = 3;
/// «от 1 жильца», «от 2 жильцов».
const FROM_PEOPLE: [&str; 3] = ["жильца", "жильцов", "жильцов"];

#[component]
pub fn HousePage() -> impl IntoView {
    let params = use_params_map();
    let id = Memo::new(move |_| params.read().get("id").and_then(|v| v.parse::<i64>().ok()));
    let house = use_query(
        move || id.get(),
        |id| async move {
            match id {
                Some(id) => api::get::<dto::HouseDetail>(&format!("/api/houses/{id}")).await,
                None => Err(ApiError { status: 404, message: "Дом не найден: в адресе страницы нет его номера".to_string() }),
            }
        },
    );
    // при переходе к другому дому прежний не показываем под новым адресом
    let current = Memo::new(move |_| house.data.get().filter(|h| Some(h.id) == id.get()));
    set_crumbs(move || {
        let mut path = vec![Crumb::link("Дома", routes::HOUSES)];
        if let Some(address) = current.with(|h| h.as_ref().map(|h| h.address.clone())) {
            path.push(Crumb::here(address));
        }
        path
    });
    view! {
        <main class="page">
            {move || match (current.get(), house.error.get()) {
                (Some(h), _) => view! { <HouseCard house=h/> }.into_any(),
                (None, Some(e)) if !house.loading.get() => view! { <Missing message=e.message back=routes::HOUSES back_label="Все дома"/> }.into_any(),
                _ => view! { <Loading/> }.into_any(),
            }}
        </main>
    }
}

#[component]
fn HouseCard(house: dto::HouseDetail) -> impl IntoView {
    let dto::HouseDetail { summary, monthly, open_appeals, timeline, timeline_total } = house;
    let dto::HouseSummary { address, territory, year_built, aliases, uk, uk_note, management_history, stats, active_prescriptions, .. } = summary;
    let about = [filled(&territory).map(|t| quotes(&t)), year_built.map(|y| format!("{y} года постройки"))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let last_appeal = timeline.iter().find(|t| t.kind == dto::TimelineKind::Appeal).and_then(|t| t.date);
    let nothing_yet = timeline.is_empty() && monthly.iter().all(|m| m.n == 0);
    let has_history = !management_history.is_empty();
    view! {
        <div class="page__head">
            <div>
                <h1 class="page__title">{address}</h1>
                {(!about.is_empty()).then(|| view! { <p class="page__sub">{about}</p> })}
                <Aliases aliases=aliases/>
            </div>
        </div>
        <div class="stack">
            <Numbers stats=stats open=open_appeals.clone() last_appeal=last_appeal/>
            <div class="grid grid--2-1 reg-cols">
                <div class="stack">
                    {if nothing_yet {
                        view! {
                            <section class="card">
                                <EmptyState>"По дому пока ничего нет: ни обращений, ни дел, ни предписаний. Когда придёт первое обращение, здесь появятся график и лента."</EmptyState>
                            </section>
                        }.into_any()
                    } else {
                        view! {
                            <section class="card">
                                <div class="card__head"><h2 class="card__title">"Обращения по месяцам"</h2><span class="card__note">"за два года"</span></div>
                                <div class="card__body"><Monthly monthly=monthly empty="За два года обращений по дому не было."/></div>
                            </section>
                            {(!open_appeals.is_empty()).then(|| view! {
                                <section class="card">
                                    <div class="card__head"><h2 class="card__title">"Открытые обращения"</h2><span class="card__note">"в том же порядке, что в очереди"</span></div>
                                    <ul class="rows reg-rows">
                                        {open_appeals.into_iter().map(|a| view! { <li><OpenRow item=a/></li> }).collect_view()}
                                    </ul>
                                </section>
                            })}
                            <Feed items=timeline total=timeline_total/>
                        }.into_any()
                    }}
                </div>
                <aside class="side" aria-label="Кто отвечает за дом">
                    <Manager uk=uk note=uk_note has_history=has_history/>
                    {has_history.then(|| view! { <History records=management_history/> })}
                    <Prescriptions list=active_prescriptions/>
                </aside>
            </div>
        </div>
    }
}

/// «в обращениях пишут и так: …» — первые три варианта, остальные по щелчку.
#[component]
fn Aliases(aliases: Vec<String>) -> impl IntoView {
    if aliases.is_empty() {
        return ().into_any();
    }
    let (all, set_all) = signal(false);
    let rest = aliases.len().saturating_sub(ALIASES_FIRST);
    let shown = move || {
        let n = if all.get() { aliases.len() } else { aliases.len().min(ALIASES_FIRST) };
        aliases[..n].join("; ")
    };
    view! {
        <p class="page__sub reg-aka">
            "в обращениях пишут и так: "{shown}
            {move || (rest > 0 && !all.get()).then(|| view! {
                <button class="more" on:click=move |_| set_all.set(true)>{format!("и ещё {rest}")}<Icon name="chevron-down" class="icon--s"/></button>
            })}
        </p>
    }
    .into_any()
}

/// Четыре числа: обращений за 90 дней, разных жильцов, всего обращений, открыто сейчас.
#[component]
fn Numbers(stats: dto::HouseStats, open: Vec<dto::QueueItem>, last_appeal: Option<NaiveDate>) -> impl IntoView {
    let recent = match stats.topics_90d.first() {
        _ if stats.appeals_total == 0 => Some("по дому ещё не писали".to_string()),
        _ if stats.appeals_90d == 0 => last_appeal.map(|d| format!("последнее — {}", date_long(d))),
        Some(top) if top.n >= 2 => {
            let topic = top.topic.as_deref().map(lower_first).unwrap_or_else(|| "без темы".to_string());
            Some(format!("чаще всего — {topic} ({})", format::number(top.n)))
        }
        _ => None,
    };
    let people = (stats.applicants_90d > 0).then(|| {
        format!(
            "{} от {} {}",
            format::count(stats.appeals_90d, format::APPEALS),
            format::number(stats.applicants_90d),
            // «от 21 жильца», но «от 11 жильцов»
            format::plural(stats.applicants_90d, FROM_PEOPLE)
        )
    });
    let first = stats.first_appeal.map(|d| format!("первое — {}", date_long(d)));
    let nearest = open.iter().min_by_key(|a| a.days_left);
    let (open_dot, open_sub) = match nearest {
        Some(a) if a.days_left < 0 => (Some("dot dot--critical".to_string()), Some("есть обращение с вышедшим сроком ответа".to_string())),
        Some(a) => (None, Some(format!("ближайший срок ответа — {}", format::date_words(a.reply_due)))),
        None if stats.appeals_total > 0 => (None, Some("все обращения по дому закрыты".to_string())),
        None => (None, None),
    };
    view! {
        <section class="grid grid--kpi" aria-label="Обращения по дому">
            <Stat label="Обращений за 90 дней" value=format::number(stats.appeals_90d) sub=recent/>
            <Stat label="Разных жильцов за 90 дней" value=format::number(stats.applicants_90d) sub=people/>
            <Stat label="Всего обращений" value=format::number(stats.appeals_total) sub=first/>
            <Stat label="Открыто сейчас" value=format::number(open.len() as i64) sub=open_sub dot=open_dot/>
        </section>
    }
}

/// Открытое обращение — строка-ссылка, как в очереди: тяжесть, проблема, одна строка «почему», срок.
#[component]
fn OpenRow(item: dto::QueueItem) -> impl IntoView {
    let here = routes::here();
    let app = use_app();
    let (received, assignee, brief) = (item.received, item.assignee, format::brief_short(&item.brief.text));
    let meta = move || {
        let who = assignee.map(|id| app.inspector_name(id));
        [Some(format!("поступило {}", format::date_words(received))), who, Some(brief.clone())].into_iter().flatten().collect::<Vec<_>>().join(" · ")
    };
    view! {
        <A href=move || routes::with_back(&routes::appeal(item.id), &here.get()) attr:class="row">
            <div class="row__title"><SeverityDot severity=item.severity.get() label=item.severity_label/><span>{item.problem.label}</span></div>
            <div class="row__meta">{meta}</div>
            <div class="row__side"><DueChip days=i64::from(item.days_left)/><Icon name="chevron-right"/></div>
        </A>
    }
}

/// Откуда известна управляющая компания: «реестр лицензий; адрес: по диапазону» → простыми словами.
fn source_words(note: &str) -> String {
    note.split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| match part {
            "адрес: точное" => "адрес совпал точно",
            "адрес: по диапазону" => "дом найден по диапазону номеров",
            "адрес: точное, УК одна" => "по адресу несколько записей, компания у всех одна",
            "адрес: по диапазону, УК одна" => "по диапазону номеров несколько записей, компания у всех одна",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// «Управляющая компания»: название-ссылка, почта, телефон, рейтинг и откуда сведения. Без компании — что это значит.
#[component]
fn Manager(uk: Option<dto::HouseUk>, note: Option<String>, has_history: bool) -> impl IntoView {
    let note = filled(&note).filter(|n| n != "нет");
    let body = match uk {
        Some(uk) => {
            let rating = match uk.rating_score {
                Some(score) => {
                    let (word, class) = rating_level(score);
                    let place = uk.rating_rank.map(|rank| format!(" · место {rank}")).unwrap_or_default();
                    view! { <span class="reg-rating"><span class=class>{word}</span><span>{format!("{score} из 100{place}")}</span></span> }.into_any()
                }
                None => view! { <span class="muted">"нет: в мониторинг компания не попала"</span> }.into_any(),
            };
            let or_missing = |value: Option<String>, missing: &'static str| match value {
                Some(v) => v.into_any(),
                None => view! { <span class="muted">{missing}</span> }.into_any(),
            };
            view! {
                <A href=routes::company(&uk.inn) attr:class="side__big">{format::company_short(&uk.name)}</A>
                <dl class="kv reg-kv">
                    <dt>"Почта"</dt><dd>{or_missing(filled(&uk.email), "не указана")}</dd>
                    <dt>"Телефон"</dt><dd>{or_missing(filled(&uk.phone), "не указан")}</dd>
                    <dt>"Рейтинг"</dt><dd>{rating}</dd>
                    {note.map(|n| view! { <dt>"Сведения"</dt><dd class="secondary">{source_words(&n)}</dd> })}
                </dl>
            }
            .into_any()
        }
        None => {
            let why = match (&note, has_history) {
                (None, false) => "В реестре лицензий этого дома нет.",
                (_, true) => "В реестре лицензий нет действующей записи: кто управлял домом раньше — ниже.",
                (Some(_), false) => "В реестре лицензий нет действующей записи об управлении этим домом.",
            };
            view! {
                <div class="reg-lead">"Не найдена"</div>
                <p class="reg-text">{why}" Получателя запроса инспектор выбирает сам в карточке обращения."</p>
            }
            .into_any()
        }
    };
    view! { <div class="card"><div class="card__body"><h3>"Управляющая компания"</h3>{body}</div></div> }
}

/// «с 29.04.2025», «01.01.2024 — 28.04.2025».
fn period(start: Option<NaiveDate>, end: Option<NaiveDate>) -> String {
    match (start, end) {
        (Some(s), Some(e)) => format!("{} — {}", format::date_full(s), format::date_full(e)),
        (Some(s), None) => format!("с {}", format::date_full(s)),
        (None, Some(e)) => format!("по {}", format::date_full(e)),
        (None, None) => "—".to_string(),
    }
}

/// «Кто управлял домом»: записи реестра лицензий от новых к старым.
#[component]
fn History(records: Vec<dto::ManagementRecord>) -> impl IntoView {
    view! {
        <div class="card">
            <div class="reg-side-head"><h3>"Кто управлял домом"</h3><span class="card__note">"по реестру лицензий"</span></div>
            <table class="table reg-table--tight">
                <thead><tr><th>"Компания"</th><th class="r">"Когда"</th></tr></thead>
                <tbody>
                    {records.into_iter().map(|m| {
                        let name = filled(&m.uk_name).map(|n| format::company_short(&n));
                        let who = match (filled(&m.uk_inn), name) {
                            (Some(inn), name) => {
                                let label = name.unwrap_or_else(|| format!("ИНН {inn}"));
                                view! { <A href=routes::company(&inn) attr:class="reg-link">{label}</A> }.into_any()
                            }
                            (None, Some(name)) => name.into_any(),
                            (None, None) => view! { <span class="muted">"не указана"</span> }.into_any(),
                        };
                        let excluded = m.excluded_date.map(|d| match filled(&m.exclusion_basis) {
                            Some(basis) => format!("исключён из лицензии {}: {basis}", format::date_full(d)),
                            None => format!("исключён из лицензии {}", format::date_full(d)),
                        });
                        view! {
                            <tr>
                                <td>{who}{excluded.map(|e| view! { <div class="reg-sub">{e}</div> })}</td>
                                <td class="r nowrap">{period(m.start_date, m.end_date)}</td>
                            </tr>
                        }
                    }).collect_view()}
                </tbody>
            </table>
        </div>
    }
}

/// «Действующие предписания». Выдуманные для показа помечены «демо»; выданные из обращения ведут в него.
#[component]
fn Prescriptions(list: Vec<dto::Prescription>) -> impl IntoView {
    let any_demo = list.iter().any(|p| p.is_demo);
    let body = if list.is_empty() {
        view! { <p class="reg-text">"Действующих предписаний по дому нет."</p> }.into_any()
    } else {
        view! {
            <ul class="reg-duties">
                {list.into_iter().map(|p| {
                    let check = match p.check_date {
                        Some(d) => format!("проверка {}", format::date_full(d)),
                        None => "проверка не назначена".to_string(),
                    };
                    let from = p.appeal_id.map(|id| view! { " · "<A href=routes::appeal(id) attr:class="linkmore">{format!("обращение №\u{a0}{id}")}</A> });
                    view! {
                        <li>
                            <div class="reg-duties__what">{p.requirement}</div>
                            <div class="reg-duties__meta">
                                {format!("{} · {} · выдано {}", p.violation_type, p.id, format::date_full(p.issued_date))}
                                {p.is_demo.then(|| view! { " "<DemoTag/> })}
                                {from}
                            </div>
                            <div class="reg-duties__state">
                                <PrescriptionState status=p.status/>
                                <span>{format!("срок до {} · {check}", format::date_full(p.deadline_date))}</span>
                            </div>
                        </li>
                    }
                }).collect_view()}
            </ul>
        }
        .into_any()
    };
    view! { <div class="card"><div class="card__body"><h3 class="hstack">"Действующие предписания"{any_demo.then(|| view! { <DemoTag/> })}</h3>{body}</div></div> }
}
