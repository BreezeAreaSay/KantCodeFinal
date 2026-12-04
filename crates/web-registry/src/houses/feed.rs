//! Лента дома: обращения, действия инспекторов, дела и предписания от новых к старым.
use crate::common::{RECORDS, filled};
use dto::{TimelineItem, TimelineKind};
use inspector_web_ui::prelude::*;
use leptos_router::{hooks::query_signal_with_options, NavigateOptions};

/// Сколько записей видно сразу; остальные — по кнопке.
const FIRST: usize = 20;

struct Tab {
    kind: Option<TimelineKind>,
    label: &'static str,
    /// Что написать, если таких записей в доме нет совсем.
    empty: &'static str,
}

const TABS: [Tab; 5] = [
    Tab { kind: None, label: "Всё", empty: "По дому пока ничего не записано." },
    Tab { kind: Some(TimelineKind::Appeal), label: "Обращения", empty: "Обращений по дому нет." },
    Tab {
        kind: Some(TimelineKind::Action),
        label: "Действия",
        empty: "Инспекторы пока ничего не делали по обращениям этого дома. Запросы в управляющую компанию, ответы и проверки появятся здесь.",
    },
    Tab { kind: Some(TimelineKind::Case), label: "Дела", empty: "Дел об административных правонарушениях по дому в реестре нет." },
    Tab { kind: Some(TimelineKind::Prescription), label: "Предписания", empty: "Предписаний по дому нет." },
];

fn kind_icon(kind: TimelineKind) -> &'static str {
    match kind {
        TimelineKind::Appeal => "message-square-text",
        TimelineKind::Action => "circle-check",
        TimelineKind::Case => "landmark",
        TimelineKind::Prescription => "file-text",
    }
}

/// Лента с вкладками по виду записи. `total` — сколько записей у дома всего: сервер отдаёт только последние.
#[component]
pub fn Feed(items: Vec<TimelineItem>, total: i64) -> impl IntoView {
    let loaded = items.len();
    let cut = total > loaded as i64;
    let note = if cut { format!("показаны последние {loaded} из {}", format::number(total)) } else { format::count(total, RECORDS) };
    let items = StoredValue::new(items);
    let (state, set_state) = query_signal_with_options::<String>("feed", NavigateOptions { replace: true, scroll: false, ..Default::default() });
    let tab = move || state.get().as_deref().and_then(|s| s.split('-').next()).and_then(|s| s.parse::<usize>().ok()).filter(|i| *i < TABS.len()).unwrap_or(0);
    let all = move || state.get().as_deref().is_some_and(|s| s.ends_with("-all"));
    let of_kind = move |kind: Option<TimelineKind>| items.with_value(|list| list.iter().filter(|t| kind.is_none_or(|k| t.kind == k)).cloned().collect::<Vec<_>>());
    view! {
        <section class="card">
            <div class="card__head"><h2 class="card__title">"Лента дома"</h2><span class="card__note">{note}</span></div>
            <div class="tabs reg-tabs" role="tablist" aria-label="Что показывать в ленте">
                {TABS.iter().enumerate().map(|(i, t)| {
                    let n = of_kind(t.kind).len();
                    view! {
                        <button class="tab" role="tab" aria-selected=move || (tab() == i).to_string()
                            on:click=move |_| { set_state.set((i != 0).then(|| i.to_string())); }>
                            {t.label}<b>{n}</b>
                        </button>
                    }
                }).collect_view()}
            </div>
            {move || {
                let t = &TABS[tab()];
                let list = of_kind(t.kind);
                if list.is_empty() {
                    let text = if cut { format!("Среди последних {loaded} записей таких нет.") } else { t.empty.to_string() };
                    return view! { <EmptyState>{text}</EmptyState> }.into_any();
                }
                let shown = if all() { list.len() } else { list.len().min(FIRST) };
                let rest = list.len() - shown;
                let show_kind = t.kind.is_none();
                view! {
                    <ul class="reg-feed">
                        {list.into_iter().take(shown).map(|item| view! { <Entry item=item show_kind=show_kind/> }).collect_view()}
                    </ul>
                    {(rest > 0).then(|| view! {
                        <div class="card__foot"><button class="btn btn--s" on:click=move |_| set_state.set(Some(format!("{}-all", tab())))>{format!("Показать ещё {rest}")}</button></div>
                    })}
                }
                .into_any()
            }}
        </section>
    }
}

/// Запись ленты: дата и вид слева, справа — что было. Открытое обращение ведёт в свою карточку.
#[component]
fn Entry(item: TimelineItem, show_kind: bool) -> impl IntoView {
    let here = routes::here();
    let answer = item.answer_text().map(str::trim).filter(|a| !a.is_empty()).map(str::to_string);
    let is_appeal = item.kind == TimelineKind::Appeal;
    let is_open = is_appeal && item.open == Some(true);
    let title = filled(&item.title).unwrap_or_else(|| if is_appeal { "Без темы" } else { "Без заголовка" }.to_string());
    // открытое обращение, а у действий и предписаний — их обращение, чтобы цепочку можно было открыть целиком
    let linked = is_open || matches!(item.kind, TimelineKind::Action | TimelineKind::Prescription);
    let title = match (linked, item.appeal_id) {
        (true, Some(id)) => view! { <A href=move || routes::with_back(&routes::appeal(id), &here.get()) attr:class="reg-feed__link">{title}</A> }.into_any(),
        _ => view! { <span>{title}</span> }.into_any(),
    };
    let when = match item.date {
        Some(d) => view! { <time datetime=d.to_string()>{format::date_full(d)}</time> }.into_any(),
        None => view! { <span>"без даты"</span> }.into_any(),
    };
    let text = item.text.trim().to_string();
    view! {
        <li>
            <div class="reg-feed__when">
                {when}
                {show_kind.then(|| view! { <span class="kind"><Icon name=kind_icon(item.kind) class="icon--s"/>{item.kind.label()}</span> })}
            </div>
            <div>
                <div class="reg-feed__title">
                    {title}
                    {is_open.then(|| view! { <span class="chip">"открыто"</span> })}
                    {(item.demo == Some(true)).then(|| view! { <DemoTag/> })}
                </div>
                {(!text.is_empty()).then(|| view! { <p class="reg-feed__text">{text}</p> })}
                {answer.map(|a| view! { <p class="reg-feed__answer">"Ответ ведомства: "{a}</p> })}
            </div>
        </li>
    }
}
