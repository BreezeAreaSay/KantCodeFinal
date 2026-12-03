//! Общее для домов и компаний: поиск с запросом в адресе страницы, рейтинг, статусы предписаний, столбцы по месяцам.
use chrono::{Datelike, Days, NaiveDate};
use inspector_web_ui::prelude::*;
use leptos_router::NavigateOptions;
use leptos_router::hooks::{use_navigate, use_query_map};
use serde::Serialize;
use std::time::Duration;

/// Сколько ждать после последней буквы, прежде чем искать.
const TYPING_DELAY: Duration = Duration::from_millis(250);

pub const COMPANIES: [&str; 3] = ["компания", "компании", "компаний"];
pub const RECORDS: [&str; 3] = ["запись", "записи", "записей"];

/// Непустая строка без пробелов по краям: в реестре пустое поле приходит и как `null`, и как `""`.
pub fn filled(value: &Option<String>) -> Option<String> {
    value.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Прямые кавычки из реестра — в ёлочки: `Городской округ "Город Калининград"` → `Городской округ «Город Калининград»`.
pub fn quotes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut opening = true;
    let mut prev = ' ';
    for c in text.chars() {
        if c == '"' {
            // после пробела или в начале — открывающая, иначе закрывающая
            opening = prev.is_whitespace() || prev == '(' || prev == '«';
            let mark = if opening { '«' } else { '»' };
            out.push(mark);
            prev = mark;
            continue;
        }
        // «" Домоуправление"» в реестре: пробел сразу за открывающей кавычкой лишний
        if c == ' ' && opening && prev == '«' {
            continue;
        }
        out.push(c);
        prev = c;
    }
    out
}

/// Прочерк в ячейке таблицы, когда значения нет.
pub fn dash() -> AnyView {
    view! { <span class="muted">"—"</span> }.into_any()
}

/// «28 июля 2026» — когда год из соседних строк не понятен.
pub fn date_long(d: NaiveDate) -> String {
    format!("{} {}", format::date_words(d), d.year())
}

/// Строчная первая буква: тема «Отопление» в середине фразы.
pub fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Уровень рейтинга: слово и класс плашки. «Низкий» — до 40 включительно: с того же порога сервер поднимает
/// приоритет обращения («у управляющей компании низкий рейтинг»).
pub fn rating_level(score: i32) -> (&'static str, &'static str) {
    match score {
        s if s <= 40 => ("низкий", "chip chip--critical"),
        s if s < 75 => ("средний", "chip chip--warning"),
        _ => ("высокий", "chip chip--good"),
    }
}

/// Рейтинг в строке таблицы: число и плашка уровня. Без рейтинга — прочерк.
#[component]
pub fn RatingCell(score: Option<i32>) -> impl IntoView {
    match score {
        Some(score) => {
            let (word, class) = rating_level(score);
            view! { <span class="reg-rating" title=format!("Рейтинг {score} из 100")><b>{score}</b><span class=class>{word}</span></span> }.into_any()
        }
        None => view! { <span class="muted" title="В рейтинге компании нет">"—"</span> }.into_any(),
    }
}

/// Точка статуса предписания: цвет только у состояния, рядом всегда подпись.
pub fn prescription_dot(status: &str) -> &'static str {
    match status {
        "исполнено" => "dot dot--good",
        "не исполнено" => "dot dot--critical",
        "срок истёк, проверка не проведена" => "dot dot--serious",
        _ => "dot dot--accent",
    }
}

/// Статус предписания: точка и подпись.
#[component]
pub fn PrescriptionState(#[prop(into)] status: String) -> impl IntoView {
    view! { <span class="kind"><span class=prescription_dot(&status)></span>{status}</span> }
}

/// Последний месяц ряда ещё идёт: столбец за него ниже остальных не потому, что обращений стало меньше.
fn month_is_partial(today: NaiveDate, last_month: &str) -> bool {
    let same_month = today.format("%Y-%m").to_string() == last_month;
    let month_goes_on = today.checked_add_days(Days::new(1)).is_some_and(|next| next.month() == today.month());
    same_month && month_goes_on
}

/// Столбцы обращений по месяцам с оговоркой о неполном последнем месяце. Если обращений не было — фраза `empty`.
#[component]
pub fn Monthly(monthly: Vec<dto::MonthCount>, #[prop(into)] empty: String) -> impl IntoView {
    let app = use_app();
    if monthly.iter().all(|m| m.n == 0) {
        return view! { <p class="muted">{empty}</p> }.into_any();
    }
    let last_month = monthly.last().map(|m| m.month.clone()).unwrap_or_default();
    let points: Vec<Point> = monthly.iter().map(|m| Point { label: format::month_label(&m.month), value: m.n as f64, before: None }).collect();
    view! {
        <BarChart points=points label_now="обращений"/>
        {move || app.today().filter(|today| month_is_partial(*today, &last_month)).map(|today| view! {
            <p class="reg-chart-note">"Последний столбец — неполный месяц: данные по "{format::date_full(today)}</p>
        })}
    }
    .into_any()
}

/// Запрос списка из адреса страницы (`?q=`), без пробелов по краям. По нему идёт запрос к серверу:
/// после возврата из карточки список остаётся тем же.
pub fn use_list_query() -> Memo<String> {
    let query = use_query_map();
    Memo::new(move |_| query.read().get("q").map(|q| q.trim().to_string()).unwrap_or_default())
}

#[derive(Serialize)]
struct InAddress {
    q: String,
}

/// Поле поиска списка. Что набрано, после короткой паузы записывается в адрес страницы (без новой записи в истории
/// браузера); `query` — запрос из адреса ([`use_list_query`]). `min_chars` и `hint` — подсказка, пока запрос короток.
#[component]
pub fn SearchField(
    /// Адрес списка: `routes::HOUSES` или `routes::COMPANIES`.
    path: &'static str,
    query: Memo<String>,
    #[prop(into)] label: String,
    #[prop(into)] placeholder: String,
    #[prop(default = 0)] min_chars: usize,
    #[prop(optional)] hint: &'static str,
) -> impl IntoView {
    let text = RwSignal::new(query.get_untracked());
    // что поле само записало в адрес: так отличаем свой переход от чужого
    let written = StoredValue::new(query.get_untracked());
    let turn = StoredValue::new(0u32);
    let navigate = use_navigate();
    // адрес сменился со стороны (например, щелчком по разделу в боковой панели) — поле подстраивается
    Effect::new(move |_| {
        let q = query.get();
        if written.get_value() != q {
            written.set_value(q.clone());
            text.set(q);
        }
    });
    let on_input = move |e: leptos::ev::Event| {
        let value = event_target_value(&e);
        text.set(value.clone());
        let mine = turn.get_value().wrapping_add(1);
        turn.set_value(mine);
        let navigate = navigate.clone();
        set_timeout(
            move || {
                // набрали ещё или экран уже закрыт
                if turn.try_get_value() != Some(mine) {
                    return;
                }
                let q = value.trim().to_string();
                if written.get_value() == q {
                    return;
                }
                written.set_value(q.clone());
                let address = format!("{path}{}", api::query_string(&InAddress { q }));
                navigate(&address, NavigateOptions { replace: true, scroll: false, ..Default::default() });
            },
            TYPING_DELAY,
        );
    };
    let too_short = move || {
        let n = text.with(|t| t.trim().chars().count());
        n > 0 && n < min_chars
    };
    view! {
        <div class="reg-find">
            <label class="reg-find__field">
                <Icon name="search"/>
                <input class="input" type="search" autocomplete="off" aria-label=label placeholder=placeholder
                    prop:value=move || text.get() on:input=on_input/>
            </label>
            {move || too_short().then(|| view! { <p class="reg-find__hint">{hint}</p> })}
        </div>
    }
}

/// Экран карточки, которой нет: ошибка сервера и ссылка обратно в список.
#[component]
pub fn Missing(#[prop(into)] message: String, back: &'static str, back_label: &'static str) -> impl IntoView {
    view! {
        <div class="vstack">
            <ErrorBox message=message/>
            <div><A href=back attr:class="linkmore">{back_label}<Icon name="arrow-right" class="icon--s"/></A></div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!(quotes("Городской округ \"Город Калининград\""), "Городской округ «Город Калининград»");
        assert_eq!(quotes("ООО \"МУК \" Домоуправление\""), "ООО «МУК «Домоуправление»");
        assert_eq!(quotes("без кавычек"), "без кавычек");
        assert_eq!(lower_first("Отопление"), "отопление");
        assert_eq!(rating_level(40).0, "низкий");
        assert_eq!(rating_level(41).0, "средний");
        assert_eq!(rating_level(74).0, "средний");
        assert_eq!(rating_level(75).0, "высокий");
        let d = |day| NaiveDate::from_ymd_opt(2026, 11, day).unwrap();
        assert_eq!(date_long(d(17)), "17 ноября 2026");
        assert!(month_is_partial(d(17), "2026-11"));
        assert!(!month_is_partial(d(30), "2026-11"));
        assert!(!month_is_partial(d(17), "2026-10"));
    }
}
