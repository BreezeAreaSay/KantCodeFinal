//! Очередь: левая колонка экрана «Обращения». Одна строка — одно решение; балл и причины живут в карточке.
use dto::{AppealId, BriefKind, CategoryCount, Counts, InspectorId, QueueFilters, QueueItem, QueueResponse};
use inspector_web_ui::ctx::QueuePosition;
use inspector_web_ui::prelude::*;
use inspector_web_ui::query::DataVersion;
use leptos::{ev, html};
use leptos_router::NavigateOptions;
use leptos_router::hooks::{query_signal_with_options, use_query_map};
use std::cell::RefCell;
use std::collections::HashSet;
use wasm_bindgen::JsCast;

/// Сколько строк приходит за один запрос и добавляет «Показать ещё».
const PAGE: u32 = 100;

thread_local! {
    static CATEGORY_CODES: RefCell<HashSet<&'static str>> = RefCell::new(HashSet::new());
}

/// Код категории с вечной жизнью: кодов в конфиге десяток, а `Scope` остаётся копируемым. Один и тот же код хранится один раз.
fn category_code(code: &str) -> &'static str {
    CATEGORY_CODES.with_borrow_mut(|known| match known.get(code) {
        Some(&known) => known,
        None => {
            let leaked: &'static str = Box::leak(code.to_string().into_boxed_str());
            known.insert(leaked);
            leaked
        }
    })
}

/// Что показывает очередь: чьи обращения и какие фильтры включены. От этого зависит запрос.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Scope {
    /// Чья очередь; `None` — весь отдел.
    assignee: Option<InspectorId>,
    urgent: bool,
    soon: bool,
    uk_waiting: bool,
    /// Код категории из конфига; `None` — все категории.
    category: Option<&'static str>,
}

impl Scope {
    fn whole_department(&self) -> bool {
        self.assignee.is_none()
    }

    fn narrowed(&self) -> bool {
        self.urgent || self.soon || self.uk_waiting || self.category.is_some()
    }

    fn filters(&self, page: u32) -> QueueFilters {
        QueueFilters {
            assignee: self.assignee,
            urgent: self.urgent,
            soon: self.soon,
            uk_waiting: self.uk_waiting,
            category: self.category.map(str::to_string),
            limit: Some(PAGE),
            offset: Some(page * PAGE),
            ..Default::default()
        }
    }
}

/// Загруженная часть очереди: несколько страниц подряд одним списком.
#[derive(Clone, Debug, PartialEq)]
struct Loaded {
    scope: Scope,
    /// Номер «версии данных», при которой список прочитан: после действия инспектора он перечитывается целиком.
    version: u32,
    pages: u32,
    total: i64,
    counts: Counts,
    categories: Vec<CategoryCount>,
    items: Vec<QueueItem>,
}

/// Читает очередь. Если прежний список того же вида и не хватает только следующих страниц — дочитывает их,
/// иначе читает все страницы заново. Старый список при этом остаётся на экране: его держит `use_query`.
async fn load(scope: Scope, pages: u32, version: u32, prev: Option<Loaded>) -> Result<Loaded, ApiError> {
    let (mut items, from) = match prev {
        Some(p) => (p.items, p.pages),
        None => (Vec::new(), 0),
    };
    let mut seen: HashSet<AppealId> = items.iter().map(|it| it.id).collect();
    let mut last = None;
    for page in from..pages {
        let part = api::get_with::<QueueResponse, _>("/api/queue", &scope.filters(page)).await?;
        let full = part.items.len() as u32 == PAGE;
        // пока читали, очередь могла сдвинуться: одно и то же обращение дважды не показываем
        items.extend(part.items.into_iter().filter(|it| seen.insert(it.id)));
        last = Some((part.total, part.counts, part.categories));
        if !full {
            break;
        }
    }
    let (total, counts, categories) = last.ok_or_else(|| ApiError { status: 0, message: "Очередь не прочитана".into() })?;
    Ok(Loaded { scope, version, pages, total, counts, categories, items })
}

/// Строка очереди и подпись «Инспектор N» для области «Весь отдел».
type Row = (QueueItem, Option<String>);

/// Проверка назначена или уже проведена (цепочка предписания началась): срок «организовать проверку» выполнен.
fn inspection_done(it: &QueueItem) -> bool {
    it.knm_date.is_some() || it.chain != dto::ChainStatus::NoChain
}

/// Ближайший из двух сроков строки и подпись, какой это срок: «проверка» (организовать контрольное мероприятие,
/// пока оно не назначено) или «ответ» (заявителю). Дней до срока; отрицательное — срок вышел.
fn nearest_due(it: &QueueItem) -> (&'static str, i32) {
    if !inspection_done(it) && it.inspect_days_left <= it.days_left {
        ("проверка", it.inspect_days_left)
    } else {
        ("ответ", it.days_left)
    }
}

/// Срок в строке очереди коротко: колонка узкая, а название проблемы важнее. «5 дн.», «завтра», «сегодня», «−3 дн.»
/// (минус — срок вышел); полными словами и с датами то же сказано в подсказке, см. [`due_tip`].
fn due_short(days: i32) -> String {
    match days {
        d if d < 0 => format!("−{} дн.", d.unsigned_abs()),
        0 => "сегодня".into(),
        1 => "завтра".into(),
        d => format!("{d} дн."),
    }
}

/// Подсказка к сроку в строке: даты и оставшиеся дни полными словами, обе даты, если проверка ещё не назначена.
fn due_tip(it: &QueueItem) -> String {
    let reply = format!(
        "ответ заявителю до {} ({})",
        format::date_words(it.reply_due),
        format::days_left_short(i64::from(it.days_left))
    );
    match (it.knm_date, it.chain) {
        (Some(_), _) => format!("проверка назначена, {reply}"),
        (None, dto::ChainStatus::NoChain) => format!(
            "проверку организовать до {} ({}), {reply}",
            format::date_words(it.inspect_due),
            format::days_left_short(i64::from(it.inspect_days_left))
        ),
        (None, _) => format!("проверка проведена, {reply}"),
    }
}

/// Ключ строки: пока видимое не изменилось, строка остаётся на месте и не теряет фокус.
fn row_key((it, owner): &Row) -> String {
    let (label, days) = nearest_due(it);
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}",
        it.id,
        it.severity.get(),
        label,
        days,
        it.problem.label,
        it.address.as_deref().unwrap_or(""),
        it.brief.text,
        owner.as_deref().unwrap_or("")
    )
}

/// Строка в списке по номеру обращения.
fn find_row(aside: NodeRef<html::Aside>, id: AppealId) -> Option<web_sys::HtmlElement> {
    let found = aside.get_untracked()?.query_selector(&format!("[data-appeal=\"{id}\"]")).ok().flatten()?;
    found.dyn_into::<web_sys::HtmlElement>().ok()
}

fn scroll_to(row: &web_sys::HtmlElement, block: web_sys::ScrollLogicalPosition) {
    let options = web_sys::ScrollIntoViewOptions::new();
    options.set_block(block);
    row.scroll_into_view_with_scroll_into_view_options(&options);
}

/// Показать строку, выбранную не щелчком: если она за краем списка — ставим её посередине, иначе ничего не двигаем.
fn reveal(list: NodeRef<html::Ul>, row: &web_sys::HtmlElement) {
    let Some(list) = list.get_untracked() else { return };
    let (frame, rect) = (list.get_bounding_client_rect(), row.get_bounding_client_rect());
    if rect.top() < frame.top() || rect.bottom() > frame.bottom() {
        scroll_to(row, web_sys::ScrollLogicalPosition::Center);
    }
}

/// Обычный щелчок левой кнопкой: с Ctrl, Shift и средней кнопкой браузер сам откроет обращение в новой вкладке.
fn plain_click(e: &ev::MouseEvent) -> bool {
    e.button() == 0 && !(e.ctrl_key() || e.meta_key() || e.shift_key() || e.alt_key())
}

fn shows_both_panes() -> bool {
    window().inner_width().ok().and_then(|width| width.as_f64()).is_some_and(|width| width > 900.0)
}

/// Очередь. `selected` — номер открытого обращения из адреса; `on_select` — (номер, заменить ли запись истории браузера).
///
/// Щелчок по строке зовёт `on_select` с `false` (в истории остаётся шаг), автовыбор первого и стрелки — с `true`.
#[component]
pub fn QueuePanel(#[prop(into)] selected: Signal<Option<i64>>, #[prop(into)] on_select: Callback<(i64, bool)>) -> impl IntoView {
    let app = use_app();
    let stay = || NavigateOptions { replace: true, scroll: false, ..Default::default() };
    let (owner, set_owner) = query_signal_with_options::<String>("scope", stay());
    let whole = Memo::new(move |_| owner.get().as_deref() == Some("all"));
    let (urgent, set_urgent) = query_signal_with_options::<bool>("urgent", stay());
    let (soon, set_soon) = query_signal_with_options::<bool>("soon", stay());
    let (uk_waiting, set_uk_waiting) = query_signal_with_options::<bool>("uk_waiting", stay());
    let (category, set_category) = query_signal_with_options::<String>("category", stay());
    let query = use_query_map();
    let scope = Memo::new(move |_| Scope {
        assignee: (!whole.get()).then(|| app.inspector.get()),
        urgent: urgent.get().unwrap_or_default(),
        soon: soon.get().unwrap_or_default(),
        uk_waiting: uk_waiting.get().unwrap_or_default(),
        category: category.get().filter(|c| !c.is_empty()).map(|c| category_code(&c)),
    });
    let position_key = move || (app.inspector.get_untracked(), query.with_untracked(routes::queue_query));
    let saved_position = move || app.queue_positions.with_value(|positions| positions.get(&position_key()).copied());
    let saved = saved_position();
    let restore_scroll = StoredValue::new(saved.map(|p| p.scroll_top));
    // После возврата из карточки дома доступны и строки, загруженные через «Показать ещё».
    let shown = RwSignal::new((scope.get_untracked(), saved.map_or(1, |p| p.pages)));
    let pages = move || {
        let now = scope.get();
        shown.with(|(of, n)| if *of == now { *n } else { 1 })
    };

    let version = use_context::<DataVersion>();
    let handle = StoredValue::new(None::<Query<Loaded>>);
    let queue = use_query(
        move || (scope.get(), pages(), version.map(|v| v.0.get()).unwrap_or(0)),
        move |(scope, pages, version)| {
            let prev = handle.get_value().and_then(|q| {
                q.data.with_untracked(|d| {
                    d.as_ref().filter(|p| p.scope == scope && p.version == version && p.pages < pages && p.items.len() as i64 >= i64::from(p.pages * PAGE)).cloned()
                })
            });
            load(scope, pages, version, prev)
        },
    );
    handle.set_value(Some(queue));
    let loaded = queue.data;

    let aside = NodeRef::<html::Aside>::new();
    let list = NodeRef::<html::Ul>::new();
    let save_position = move || {
        if let Some(list) = list.get_untracked().filter(|l| l.client_height() > 0) {
            let position = QueuePosition { pages: pages(), scroll_top: list.scroll_top(), selected: selected.get_untracked() };
            app.queue_positions.update_value(|positions| {
                positions.insert(position_key(), position);
            });
        }
    };
    // строка, выбранная в самом списке (щелчком или стрелками): её не нужно искать и подкручивать
    let picked = StoredValue::new(None::<AppealId>);
    // выбор, пришедший снаружи (ссылка, поиск, только что добавленное): один раз показываем, где он в очереди
    let to_reveal = StoredValue::new(None::<AppealId>);
    let seen = StoredValue::new(None::<Option<AppealId>>);

    // список загрузился, а обращение не выбрано — открываем первое; один раз, пока выбор пуст
    let auto_selected = StoredValue::new(false);
    Effect::new(move |_| {
        if selected.get().is_some() {
            auto_selected.set_value(false);
            return;
        }
        let now = scope.get();
        let first = loaded.with(|d| d.as_ref().filter(|l| l.scope == now).and_then(|l| l.items.first().map(|it| it.id)));
        if shows_both_panes() && let Some(id) = first
            && !auto_selected.get_value()
        {
            auto_selected.set_value(true);
            on_select.run((id, true));
        }
    });

    Effect::new(move |_| {
        let now = selected.get();
        loaded.track();
        if seen.get_value() != Some(now) {
            if !shows_both_panes() && now.is_none() {
                restore_scroll.set_value(saved_position().map(|p| p.scroll_top));
            }
            seen.set_value(Some(now));
            let here = now.is_some() && picked.get_value() == now;
            let returning = now.is_some() && restore_scroll.with_value(Option::is_some)
                && saved_position().is_some_and(|position| position.selected == now);
            picked.set_value(None);
            to_reveal.set_value(if here || returning { None } else { now });
        }
        if !shows_both_panes() && now.is_some() {
            return;
        }
        let ready = loaded.with(|data| data.as_ref().is_some_and(|queue| queue.scope == scope.get() && queue.pages == pages()));
        if ready && let Some(offset) = restore_scroll.try_update_value(Option::take).flatten() {
            request_animation_frame(move || {
                if let Some(list) = list.get_untracked() {
                    list.set_scroll_top(offset);
                }
            });
        }
        if let Some(id) = to_reveal.get_value() {
            // строки рисуются после этого эффекта: ищем строку на следующем кадре
            request_animation_frame(move || {
                if to_reveal.try_get_value().flatten() != Some(id) {
                    return;
                }
                if let Some(row) = find_row(aside, id) {
                    reveal(list, &row);
                    to_reveal.set_value(None);
                }
            });
        }
    });

    // смена фильтра или специалиста возвращает список к началу
    Effect::new(move |before: Option<Scope>| {
        let now = scope.get();
        if before.is_some_and(|b| b != now) {
            to_reveal.set_value(None);
            restore_scroll.set_value(None);
            if let Some(l) = list.get_untracked() {
                l.set_scroll_top(0);
            }
        }
        now
    });

    let pick = move |id: AppealId, replace: bool| {
        save_position();
        app.queue_positions.update_value(|positions| {
            if let Some(position) = positions.get_mut(&position_key()) {
                position.selected = Some(id);
            }
        });
        picked.set_value(Some(id));
        on_select.run((id, replace));
    };

    // Стрелки листают очередь, пока фокус в ней или нигде (не в поле и не в окне). «Нигде» считается очередью,
    // пока последний щелчок был в ней или щелчков ещё не было: после щелчка по карточке стрелки снова прокручивают карточку.
    let queue_active = StoredValue::new(true);
    let presses = window_event_listener(ev::pointerdown, move |e| {
        let target = e.target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
        queue_active.set_value(aside.get_untracked().is_some_and(|a| a.contains(target.as_ref())));
    });
    on_cleanup(move || presses.remove());
    let keys = window_event_listener(ev::keydown, move |e| {
        let down = match e.key().as_str() {
            "ArrowDown" => true,
            "ArrowUp" => false,
            _ => return,
        };
        if e.default_prevented() || e.ctrl_key() || e.meta_key() || e.alt_key() || e.shift_key() {
            return;
        }
        let Some(target) = e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) else { return };
        let inside = aside.get_untracked().is_some_and(|a| a.contains(Some(&target)));
        let nowhere = target.tag_name() == "BODY" && queue_active.get_value();
        if !(inside || nowhere) || document().query_selector("dialog[open]").ok().flatten().is_some() {
            return;
        }
        let ids = loaded.with_untracked(|d| d.as_ref().map(|l| l.items.iter().map(|it| it.id).collect::<Vec<_>>()).unwrap_or_default());
        if ids.is_empty() {
            return;
        }
        e.prevent_default();
        let at = selected.get_untracked().and_then(|s| ids.iter().position(|id| *id == s));
        let next = match at {
            None => 0,
            Some(i) if down => (i + 1).min(ids.len() - 1),
            Some(i) => i.saturating_sub(1),
        };
        if at == Some(next) {
            return;
        }
        let id = ids[next];
        if let Some(row) = find_row(aside, id) {
            let quiet = web_sys::FocusOptions::new();
            quiet.set_prevent_scroll(true);
            let _ = row.focus_with_options(&quiet);
            scroll_to(&row, web_sys::ScrollLogicalPosition::Nearest);
        }
        pick(id, true);
    });
    on_cleanup(move || keys.remove());

    let stale = move || loaded.with(|d| d.as_ref().is_some_and(|l| l.scope != scope.get()));
    let total = move || loaded.with(|d| d.as_ref().map(|l| format::count(l.total, format::APPEALS)));
    // счётчики на плашках — по области загруженного списка («мои» или весь отдел); остальные фильтры на них не влияют
    let count = move |of: fn(&Counts) -> i64, whole_department: Option<bool>| {
        loaded
            .with(|d| d.as_ref().filter(|l| whole_department.is_none_or(|w| w == l.scope.whole_department())).map(|l| of(&l.counts)))
            .map(|n| view! { <b>{format::number(n)}</b> })
    };
    // категории и их числа — по области загруженного списка; пока список не прочитан, выбранная категория остаётся в списке без числа
    let categories = move || loaded.with(|d| d.as_ref().map(|l| l.categories.clone()).unwrap_or_default());
    let rows = move || {
        loaded.with(|d| {
            let Some(l) = d else { return Vec::new() };
            let named = l.scope.whole_department();
            l.items.iter().map(|it| (it.clone(), it.assignee.filter(|_| named).map(|a| app.inspector_name(a)))).collect::<Vec<Row>>()
        })
    };

    view! {
        <aside class="queue" aria-label="Очередь" node_ref=aside>
            <div class="queue__head">
                <div class="queue__title">
                    "Очередь"<small>{total}</small><span class="spacer"></span>
                    <button class="iconbtn" title="Новое обращение" aria-label="Новое обращение" on:click=move |_| app.new_appeal_open.set(true)>
                        <Icon name="plus"/>
                    </button>
                </div>
                <div class="filters" role="group" aria-label="Что показывать">
                    <button class="filter" aria-pressed=move || (!whole.get()).to_string() on:click=move |_| set_owner.set(None)>
                        "Мои"{move || count(|c| c.open, Some(false))}
                    </button>
                    <button class="filter" title="Авария, угроза жизни или нет услуги"
                        aria-pressed=move || scope.get().urgent.to_string() on:click=move |_| set_urgent.set((!scope.get_untracked().urgent).then_some(true))>
                        "Срочные"{move || count(|c| c.urgent, None)}
                    </button>
                    <button class="filter" title="До срока ответа заявителю пять дней или меньше, просроченные тоже"
                        aria-pressed=move || scope.get().soon.to_string() on:click=move |_| set_soon.set((!scope.get_untracked().soon).then_some(true))>
                        "Срок до 5 дней"{move || count(|c| c.reply_soon + c.reply_overdue, None)}
                    </button>
                    <button class="filter" title="Запрос в управляющую компанию отправлен, ответа ещё нет"
                        aria-pressed=move || scope.get().uk_waiting.to_string() on:click=move |_| set_uk_waiting.set((!scope.get_untracked().uk_waiting).then_some(true))>
                        "Ждём УК"{move || count(|c| c.uk_waiting + c.uk_overdue, None)}
                    </button>
                    <button class="filter" aria-pressed=move || whole.get().to_string() on:click=move |_| set_owner.set(Some("all".into()))>
                        "Весь отдел"{move || count(|c| c.open, Some(true))}
                    </button>
                </div>
            </div>
            <div class="queue__cats">
                <label class="queue__catlabel" for="queue-category">"Категория"</label>
                <select id="queue-category" class="select" aria-label="Категория обращений"
                    on:change=move |e| {
                        let value = event_target_value(&e);
                        set_category.set((!value.is_empty()).then_some(value));
                    }>
                    <option value="" selected=move || scope.get().category.is_none()>"Все категории"</option>
                    {move || {
                        // выбранной категории нет в ответе (список ещё читается или код из старой ссылки): оставляем её в выборе
                        let chosen = scope.get().category;
                        let absent = chosen.filter(|c| !categories().iter().any(|it| it.code == *c));
                        absent.map(|code| view! { <option value=code selected=true>{code}</option> })
                    }}
                    {move || {
                        let chosen = scope.get().category;
                        categories().into_iter().map(|c| {
                            let picked = chosen == Some(c.code.as_str());
                            view! {
                                <option value=c.code.clone() selected=picked disabled=c.count == 0 && !picked>
                                    {format!("{} · {}", c.label, format::number(c.count))}
                                </option>
                            }
                        }).collect_view()
                    }}
                </select>
            </div>
            {move || {
                // обновить не вышло, но прежний список на месте: говорим об этом над списком, чтобы было видно при любой прокрутке
                let error = queue.error.get().filter(|_| loaded.with(Option::is_some))?;
                Some(view! {
                    <div class="queue__pad">
                        <div class="note">
                            <Icon name="triangle-alert"/>
                            <div>
                                {format!("Очередь не обновилась, показано загруженное раньше. {} ", error.message)}
                                <button class="queue__link" on:click=move |_| queue.refetch()>"Повторить"</button>
                            </div>
                        </div>
                    </div>
                })
            }}
            <ul class="queue__list" class:is-stale=stale node_ref=list aria-busy=move || queue.loading.get().to_string()
                on:scroll=move |_| save_position()>
                <For each=rows key=row_key children=move |(it, owner): Row| {
                    let id = it.id;
                    let address = it.address.as_deref().map(format::address_short).unwrap_or_else(|| "адрес не указан".to_string());
                    let address = match owner {
                        Some(name) => format!("{address} · {name}"),
                        None => address,
                    };
                    // строка «почему» короче причины из карточки и обрезается по ширине колонки: целиком её показывает подсказка
                    let why_full = it.brief.text.clone();
                    let why = format::brief_short(&it.brief.text);
                    let (due_label, due_days) = nearest_due(&it);
                    let due_tip = due_tip(&it);
                    let why = match it.brief.kind {
                        BriefKind::State => view! { <span class="qrow__state"><Icon name="send" class="icon--s"/>{why}</span> }.into_any(),
                        _ => why.into_any(),
                    };
                    view! {
                        <li>
                            <a class="qrow" href=move || format!("{}{}", routes::appeal(id), query.with(routes::queue_query)) data-appeal=id.to_string()
                                aria-current=move || (selected.get() == Some(id)).then_some("true")
                                on:click=move |e| {
                                    if plain_click(&e) {
                                        e.prevent_default();
                                        // повторный щелчок по открытому обращению не добавляет шаг в историю
                                        if selected.get_untracked() != Some(id) {
                                            pick(id, false);
                                        }
                                    }
                                }>
                                <div class="qrow__title"><SeverityDot severity=it.severity.get() label=it.severity_label/><span>{it.problem.label}</span></div>
                                <div class=if due_days <= 2 { "qrow__due qrow__due--hot" } else { "qrow__due" } title=due_tip>
                                    {format!("{due_label} · {}", due_short(due_days))}
                                </div>
                                <div class="qrow__addr">{address}</div>
                                <div class="qrow__why" title=why_full>{why}</div>
                            </a>
                        </li>
                    }
                }/>
                {move || {
                    let error = queue.error.get();
                    let Some((n, total, read, of)) = loaded.with(|d| d.as_ref().map(|l| (l.items.len() as i64, l.total, l.pages, l.scope))) else {
                        return match error {
                            Some(e) => view! {
                                <li class="queue__empty">
                                    <ErrorBox message=e.message/>
                                    <button class="btn btn--s" on:click=move |_| queue.refetch()>"Повторить"</button>
                                </li>
                            }.into_any(),
                            None => view! { <li><Loading/></li> }.into_any(),
                        };
                    };
                    if n == 0 && of.narrowed() {
                        view! {
                            <li class="queue__empty">
                                "Под фильтры ничего не подошло"
                                <button class="btn btn--s" on:click=move |_| { set_urgent.set(None); set_soon.set(None); set_uk_waiting.set(None); set_category.set(None); }>"Сбросить фильтры"</button>
                            </li>
                        }.into_any()
                    } else if n == 0 && of.whole_department() {
                        view! { <li class="queue__empty">"Очередь пуста: открытых обращений нет. Новые появятся здесь, когда их добавят или загрузят выгрузкой."</li> }.into_any()
                    } else if n == 0 {
                        view! {
                            <li class="queue__empty">
                                "У вас нет открытых обращений. Новые появятся здесь, когда их добавят или передадут вам."
                                <button class="btn btn--s" on:click=move |_| set_owner.set(Some("all".into()))>"Показать весь отдел"</button>
                            </li>
                        }.into_any()
                    } else if n < total {
                        view! {
                            <li class="queue__more">
                                <span>{format!("Показано {} из {}", format::number(n), format::number(total))}</span>
                                <button class="btn btn--s" disabled=move || queue.loading.get()
                                    on:click=move |_| {
                                        // дочитываем следующую сотню; список остаётся там, где его читают
                                        if scope.get_untracked() == of {
                                            to_reveal.set_value(None);
                                            shown.set((of, read + 1));
                                            save_position();
                                        }
                                    }>
                                    {move || if queue.loading.get() && pages() > read { "Загружаем…" } else { "Показать ещё" }}
                                </button>
                            </li>
                        }.into_any()
                    } else {
                        ().into_any()
                    }
                }}
            </ul>
        </aside>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(days_left: i32, inspect_days_left: i32, knm_date: Option<&str>) -> QueueItem {
        serde_json::from_value(json!({
            "id": 1, "received": "2026-11-02", "source": "ПОС", "address": null, "house_id": null, "territory": null, "topic": null,
            "text": "", "problem": {"code": "cleaning", "label": "Уборка"}, "score": 20, "severity": 1, "severity_label": "содержание дома",
            "days_left": days_left, "reply_due": "2026-12-02", "inspect_due": "2026-11-22", "inspect_days_left": inspect_days_left,
            "reasons": [], "uk_status": "нет запроса", "citizen_status": "нет ответа", "uk_due": null, "knm_date": knm_date,
            "assignee": 1, "uk": null, "brief": {"kind": "reason", "text": ""}
        }))
        .expect("строка очереди")
    }

    /// Пока проверка не назначена, ближайший срок — срок проверки: он всегда раньше срока ответа.
    #[test]
    fn nearest_due_is_the_inspection_until_it_is_planned() {
        assert_eq!(nearest_due(&item(12, 7, None)), ("проверка", 7));
        assert_eq!(nearest_due(&item(3, -2, None)), ("проверка", -2));
        // проверка назначена — остаётся ответ заявителю
        assert_eq!(nearest_due(&item(12, 7, Some("2026-11-25"))), ("ответ", 12));
        // сроки равны — подпись «проверка»: её нужно организовать, ответ без неё не написать
        assert_eq!(nearest_due(&item(5, 5, None)), ("проверка", 5));
        // если ответ ближе (в конфиге запас до срока ответа меньше срока проверки) — подпись «ответ»
        assert_eq!(nearest_due(&item(2, 4, None)), ("ответ", 2));
    }

    /// Проверка проведена (цепочка предписания началась): срок «организовать проверку» выполнен, остаётся ответ заявителю.
    #[test]
    fn nearest_due_after_the_inspection_was_held() {
        let mut held = item(12, -9, None);
        held.chain = dto::ChainStatus::Active;
        assert_eq!(nearest_due(&held), ("ответ", 12));
        assert!(due_tip(&held).starts_with("проверка проведена"));
    }

    #[test]
    fn tip_names_both_dates_until_the_inspection_is_planned() {
        assert_eq!(
            due_tip(&item(12, 7, None)),
            "проверку организовать до 22 ноября (7 дней), ответ заявителю до 2 декабря (12 дней)"
        );
        assert_eq!(
            due_tip(&item(12, -3, Some("2026-11-25"))),
            "проверка назначена, ответ заявителю до 2 декабря (12 дней)"
        );
        assert_eq!(
            due_tip(&item(4, -21, None)),
            "проверку организовать до 22 ноября (просрочено 21 день), ответ заявителю до 2 декабря (4 дня)"
        );
    }

    /// В узкой колонке срок короткий, чтобы не вытеснять название проблемы.
    #[test]
    fn short_due_fits_the_narrow_column() {
        assert_eq!(due_short(27), "27 дн.");
        assert_eq!(due_short(2), "2 дн.");
        assert_eq!(due_short(1), "завтра");
        assert_eq!(due_short(0), "сегодня");
        assert_eq!(due_short(-1), "−1 дн.");
        assert_eq!(due_short(-142), "−142 дн.");
        // самая длинная подпись в строке не длиннее прежнего «просрочено 22 дня» с запасом
        assert!(format!("проверка · {}", due_short(-142)).chars().count() <= 20);
    }
}
