//! Мой день: стартовый экран инспектора. Макет — `design/my-day.html`, всё приходит одним запросом `GET /api/overview`.
use chrono::NaiveDate;
use dto::{CitizenStatus, Counts, DeadlineItem, DeadlineKind, HotHouse, Incoming, InspectorId, Overview, OverviewCounts, OverviewDay, OverviewQuery, QueueItem};
use inspector_web_ui::prelude::*;

/// Ответ сервера вместе с номером специалиста, для которого он пришёл: после смены специалиста
/// на экране ещё прежние числа, и их надо приглушить, пока не придут новые.
type Day = Query<(InspectorId, Overview)>;

fn day<T>(q: Day, f: impl FnOnce(&Overview) -> T) -> Option<T> {
    q.data.with(|d| d.as_ref().map(|(_, o)| f(o)))
}

const REQUESTS_DATIVE: [&str; 3] = ["запросу", "запросам", "запросам"];

#[component]
pub fn HomePage() -> impl IntoView {
    let app = use_app();
    set_crumbs(|| vec![Crumb::here("Мой день")]);
    let overview: Day = use_query(
        move || app.inspector.get(),
        |id| async move { api::get_with::<Overview, _>("/api/overview", &OverviewQuery { assignee: id }).await.map(|o| (id, o)) },
    );
    let stale = move || overview.data.with(|d| d.as_ref().is_some_and(|(id, _)| *id != app.inspector.get()));
    let n = move |pick: fn(&OverviewCounts) -> i64| day(overview, |o| pick(&o.counts)).unwrap_or(0);
    // поступления от специалиста не зависят: график не перерисовывается, когда меняются только счётчики
    let points = Memo::new(move |_| day(overview, |o| points_of(&o.incoming)).unwrap_or_default());
    view! {
        <main class="page">
            <div class="page__head">
                <div>
                    <h1 class="page__title">"Мой день"</h1>
                    <p class="page__sub">{move || format!("{} · сначала то, что нельзя отложить", app.inspector_name(app.inspector.get()))}</p>
                </div>
                <span class="spacer"></span>
                <button class="btn" on:click=move |_| app.import_open.set(true)><Icon name="upload"/>"Загрузить выгрузку"</button>
                <button class="btn btn--primary" on:click=move |_| app.new_appeal_open.set(true)><Icon name="plus"/>"Новое обращение"</button>
            </div>

            {move || overview.error.get().map(|e| {
                let message = if overview.data.with(Option::is_some) { format!("{} Ниже — то, что загрузилось раньше.", sentence(&e.message)) } else { e.message };
                view! {
                    <div class="home__error">
                        <ErrorBox message=message/>
                        <button class="btn" disabled=move || overview.loading.get() on:click=move |_| overview.refetch()>"Повторить"</button>
                    </div>
                }
            })}

            <Show when=move || overview.data.with(Option::is_some) fallback=move || overview.error.with(Option::is_none).then(|| view! { <Loading/> })>
                <div class:is-stale=stale>
                    <section class="grid grid--kpi" aria-label="Мои обращения">
                        <Stat label="В работе" value=Signal::derive(move || format::number(n(|c| c.mine.open)))
                            aside=Signal::derive(move || Some(format::number(n(|c| c.all.open)))) sub="у меня · в отделе"/>
                        <Stat label="Срочные" value=Signal::derive(move || format::number(n(|c| c.mine.urgent)))
                            dot=Signal::derive(move || (n(|c| c.mine.urgent) > 0).then(|| "dot dot--critical".to_string()))
                            sub="авария, угроза жизни или нет услуги"/>
                        <Stat label="Ответить за 5 дней" value=Signal::derive(move || format::number(n(|c| c.mine.reply_soon)))
                            dot=Signal::derive(move || (n(|c| c.mine.reply_soon) > 0).then(|| "dot dot--warning".to_string()))
                            sub=Signal::derive(move || day(overview, |o| nearest_due_phrase(o.nearest_reply_due, o.today)))/>
                        <Stat label="Срок вышел" value=Signal::derive(move || format::number(n(|c| c.mine.reply_overdue)))
                            aside=Signal::derive(move || Some(format::number(n(|c| c.all.reply_overdue))))
                            dot=Signal::derive(move || Some(if n(|c| c.mine.reply_overdue) > 0 { "dot dot--critical" } else { "dot dot--good" }.to_string()))
                            sub="у меня · в отделе"/>
                    </section>

                    <div class="grid grid--2-1" style="margin-top:16px; align-items:start">
                        <section class="card">{move || day(overview, take_now)}</section>
                        <section class="stack">
                            <div class="card">
                                <div class="card__head"><h2 class="card__title">"Сегодня"</h2></div>
                                {move || day(overview, today_rows)}
                            </div>
                        </section>
                    </div>

                    <div class="grid grid--2-1" style="margin-top:16px">
                        <section class="card">
                            <div class="card__head">
                                <h2 class="card__title">"Поступления по дням"</h2><span class="card__note">"темы жилищного надзора, вся область"</span>
                                <span class="spacer"></span>
                                <div class="legend">
                                    <span><i></i>{move || day(overview, |o| format!("{} — {}", format::date_axis(o.incoming.from), format::date_axis(o.incoming.to)))}</span>
                                    <span><i class="muted"></i>"год назад"</span>
                                </div>
                            </div>
                            <div class="card__body">
                                <div class="stat__row" style="margin:0 0 14px">
                                    <span class="stat__value">{move || day(overview, |o| format::number(o.incoming.total))}</span>
                                    {move || day(overview, |o| delta(&o.incoming))}
                                </div>
                                <LineChart points=points label_now="в этом году" label_before="год назад" height=280.0/>
                            </div>
                        </section>
                        <section class="card home__houses">
                            <div class="card__head"><h2 class="card__title">"Где жалуются разные жильцы"</h2><span class="card__note">"за 90 дней"</span></div>
                            {move || day(overview, |o| hot_houses(&o.hot_houses))}
                        </section>
                    </div>
                </div>
            </Show>
        </main>
    }
}

/// «Взять сейчас»: первые строки очереди специалиста и ссылка на всю очередь.
fn take_now(o: &Overview) -> impl IntoView + use<> {
    let items: Vec<QueueItem> = o.take_now.iter().take(5).cloned().collect();
    let open = o.counts.mine.open;
    let note = match items.len() {
        0 => None,
        5 => Some("первые пять из очереди: тяжесть, норматив, срок ответа"),
        _ => Some("по порядку очереди: тяжесть, норматив, срок ответа"),
    };
    view! {
        <div class="card__head"><h2 class="card__title">"Взять сейчас"</h2>{note.map(|n| view! { <span class="card__note">{n}</span> })}</div>
        {if items.is_empty() {
            view! { <EmptyState>"Очередь пуста: новых обращений нет"</EmptyState> }.into_any()
        } else {
            view! { <ul class="rows" style="margin-top:12px">{items.into_iter().map(appeal_row).collect_view()}</ul> }.into_any()
        }}
        {(open > 0).then(|| view! {
            <div class="card__foot">
                <A href=routes::APPEALS attr:class="linkmore">{format!("Вся очередь — {}", format::count(open, format::APPEALS))}<Icon name="arrow-right" class="icon--s"/></A>
            </div>
        })}
    }
}

/// Строка обращения: вся строка — ссылка на карточку.
fn appeal_row(item: QueueItem) -> impl IntoView {
    let meta = appeal_meta(&item);
    // подпись целиком видна при наведении, если в строку она не поместилась
    let tip = meta.clone();
    // после итогового ответа срок уже не горит: плашку «ответить за…» не показываем
    let due = if item.citizen_status == CitizenStatus::Final {
        view! { <span class="chip">"ответ отправлен"</span> }.into_any()
    } else {
        view! { <DueChip days=i64::from(item.days_left)/> }.into_any()
    };
    view! {
        <li><A href=routes::appeal(item.id) attr:class="row">
            <div class="row__title"><SeverityDot severity=item.severity.get() label=item.severity_label/><span>{item.problem.label}</span></div>
            <div class="row__meta" title=tip>{meta}</div>
            <div class="row__side">{due}<Icon name="chevron-right"/></div>
        </A></li>
    }
}

/// Строка пояснения под названием проблемы: адрес · УК коротко · одна строка «почему» с сервера.
/// Если УК нет, сервер сам пишет об этом в `brief`, поэтому отдельного «УК не найдена» здесь нет.
fn appeal_meta(item: &QueueItem) -> String {
    let mut parts = vec![address_or_none(item.address.as_deref())];
    if let Some(uk) = &item.uk {
        parts.push(format::company_short(&uk.name));
    }
    if !item.brief.text.trim().is_empty() {
        parts.push(item.brief.text.clone());
    }
    parts.join(" · ")
}

/// Строка карточки «Сегодня»: значок, заголовок, подпись и переход на свой экран.
/// `tip` — подпись целиком: её видно при наведении, если в узкой колонке она не поместилась.
#[component]
fn DayRow(href: &'static str, icon: &'static str, #[prop(into)] title: String, #[prop(into)] tip: String, children: Children) -> impl IntoView {
    view! {
        <li><A href=href attr:class="row">
            <div class="row__title"><Icon name=icon class="muted"/><span>{title}</span></div>
            <div class="row__meta" style="padding-left:25px" title=tip>{children()}</div>
            <div class="row__side"><Icon name="chevron-right"/></div>
        </A></li>
    }
}

/// «Сегодня»: выезды, сроки и запросы в управляющие компании.
fn today_rows(o: &Overview) -> impl IntoView + use<> {
    let (visits_title, visits_meta) = visits_row(&o.day);
    let deadlines = deadlines_title(&o.day);
    // ближайший срок: что это (у предписаний — с пометкой «демо») и где
    let next = o.day.next_deadline.as_ref().map(|d| {
        let what = format!("{}{}", next_deadline_prefix(&o.day, d), deadline_label(d.kind));
        (what, d.prescription_id.is_some(), address_or_none(d.address.as_deref()))
    });
    let no_next = if o.day.deadlines_overdue > 0 { "других сроков впереди нет" } else { "впереди сроков пока нет" };
    let deadlines_tip = match &next {
        Some((what, demo, address)) => format!("{what}{} · {address}", if *demo { " (демо)" } else { "" }),
        None => no_next.to_string(),
    };
    let (uk_title, uk_meta) = uk_row(&o.counts.mine);
    view! {
        <ul class="rows" style="margin-top:12px">
            <DayRow href=routes::VISITS icon="route" title=visits_title tip=visits_meta.clone()>{visits_meta}</DayRow>
            <DayRow href=routes::DEADLINES icon="calendar-clock" title=deadlines tip=deadlines_tip>
                {match next {
                    // предписания выдуманы: пометка стоит до адреса, чтобы её не срезало многоточием
                    Some((what, demo, address)) => view! { {what}{demo.then(|| view! { " "<DemoTag/> })}" · "{address} }.into_any(),
                    None => no_next.into_any(),
                }}
            </DayRow>
            <DayRow href=routes::APPEALS icon="mail" title=uk_title tip=uk_meta.clone()>{uk_meta}</DayRow>
        </ul>
    }
}

/// Выезды на сегодня: заголовок и подпись.
fn visits_row(day: &OverviewDay) -> (String, String) {
    if day.visits <= 0 {
        return ("Выездов нет".into(), "на сегодня ничего не назначено".into());
    }
    let meta = match day.visits_km {
        Some(km) if km >= 0.5 => format!("около {} км", format::number(km.round() as i64)),
        Some(_) => "меньше километра".into(),
        None => "адреса и порядок объезда — в «Выездах»".into(),
    };
    (format::count(day.visits, format::VISITS), meta)
}

/// Заголовок строки сроков: просроченное важнее сегодняшнего, сегодняшнее — завтрашнего.
fn deadlines_title(day: &OverviewDay) -> String {
    if day.deadlines_overdue > 0 {
        format!("Просрочено: {}", format::number(day.deadlines_overdue))
    } else if day.deadlines_today > 0 {
        format!("Сегодня: {}", format::count(day.deadlines_today, format::DEADLINES))
    } else if day.deadlines_tomorrow > 0 {
        format!("{} завтра", format::count(day.deadlines_tomorrow, format::DEADLINES))
    } else {
        "Сроков на сегодня и завтра нет".into()
    }
}

/// Когда ближайший срок, если заголовок строки говорит не о его дне: «завтра: », «20 ноября: ».
/// Если заголовок уже называет этот день («Сегодня: 6 сроков», «1 срок завтра»), приставка не нужна.
/// Приставка короткая: колонка узкая, а после неё должны поместиться вид срока и пометка «демо».
fn next_deadline_prefix(day: &OverviewDay, next: &DeadlineItem) -> String {
    if day.deadlines_overdue == 0 && (day.deadlines_today > 0 || day.deadlines_tomorrow > 0) {
        return String::new();
    }
    match next.days {
        ..=0 => "сегодня: ".into(),
        1 => "завтра: ".into(),
        _ => format!("{}: ", format::date_words(next.date)),
    }
}

/// Вид срока, как на экране «Сроки»: контрольное мероприятие там называется проверкой.
fn deadline_label(kind: DeadlineKind) -> &'static str {
    match kind {
        DeadlineKind::Knm => "проверка",
        other => other.label(),
    }
}

/// Запросы в управляющие компании: «не ответила в срок» важнее, чем «ждём».
fn uk_row(mine: &Counts) -> (String, String) {
    let waiting = format!("ответа по {}", format::count(mine.uk_waiting, REQUESTS_DATIVE));
    if mine.uk_overdue > 0 {
        let meta = if mine.uk_waiting > 0 { format!("ещё ждём {waiting}") } else { "по таким обращениям можно назначить проверку".into() };
        (format!("УК не ответила в срок: {}", format::number(mine.uk_overdue)), meta)
    } else if mine.uk_waiting > 0 {
        (format!("Ждём {waiting}"), "на ответ у компании три рабочих дня".into())
    } else {
        ("Запросов в УК нет".into(), "ответы появятся здесь".into())
    }
}

/// «Где жалуются разные жильцы»: полоса каждого дома — относительно первого.
fn hot_houses(houses: &[HotHouse]) -> impl IntoView + use<> {
    if houses.is_empty() {
        return view! { <EmptyState>"За 90 дней нет домов, где жаловались бы разные жильцы"</EmptyState> }.into_any();
    }
    let max = houses.iter().map(|h| h.applicants_90d).max().unwrap_or(0) as f64;
    let rows = houses
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, h)| {
            // единицу измерения называем один раз, у первого дома: дальше столбец чисел читается и так
            let value = if i == 0 { format::count(h.applicants_90d, format::PEOPLE) } else { format::number(h.applicants_90d) };
            let uk = h.uk_name.as_deref().map(format::company_short).unwrap_or_else(|| "УК не найдена".to_string());
            view! {
                <div>
                    <div class="meter__top">
                        <A href=routes::house(h.house_id) attr:class="meter__name">{address_short(&h.address)}</A>
                        <span class="meter__value" title="Разных жильцов за 90 дней">{value}</span>
                    </div>
                    <MeterBar value=h.applicants_90d as f64 max=max/>
                    <div class="meter__sub">{format!("{} · {}", format::count(h.appeals_90d, format::APPEALS), uk)}</div>
                </div>
            }
        })
        .collect_view();
    view! {
        <div class="card__body"><div class="meters">{rows}</div></div>
        <div class="card__foot"><A href=routes::HOUSES attr:class="linkmore">"Все дома"<Icon name="arrow-right" class="icon--s"/></A></div>
    }
    .into_any()
}

fn points_of(incoming: &Incoming) -> Vec<Point> {
    incoming.days.iter().map(|d| Point { label: format::date_axis(d.day), value: d.n as f64, before: Some(d.before as f64) }).collect()
}

/// Фраза рядом с крупным числом поступлений и стрелка к ней.
fn delta(incoming: &Incoming) -> impl IntoView + use<> {
    let (trend, text) = compare_phrase(incoming.total, incoming.total_before);
    let icon = match trend {
        Trend::Up => Some("arrow-up-right"),
        Trend::Down => Some("arrow-down-right"),
        Trend::Same => None,
    };
    view! { <span class="delta">{icon.map(|name| view! { <Icon name=name class="icon--s"/> })}<span>{text}</span></span> }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trend {
    Up,
    Down,
    Same,
}

/// Сравнение с тем же периодом год назад: «на 59 % больше, чем год назад (377)».
/// Если год назад обращений не было, процентов нет: делить не на что.
fn compare_phrase(total: i64, before: i64) -> (Trend, String) {
    if before <= 0 {
        let text = if total > 0 { "год назад за эти дни обращений не было" } else { "как и год назад, обращений не было" };
        return (Trend::Same, text.into());
    }
    let was = format::number(before);
    let percent = ((total as f64 / before as f64 - 1.0) * 100.0).round() as i64;
    match percent {
        0 if total == before => (Trend::Same, format!("столько же, сколько год назад ({was})")),
        0 => (Trend::Same, format!("почти столько же, сколько год назад ({was})")),
        p if p > 0 => (Trend::Up, format!("на {}\u{a0}% больше, чем год назад ({was})", format::number(p))),
        p => (Trend::Down, format!("на {}\u{a0}% меньше, чем год назад ({was})", format::number(-p))),
    }
}

/// Подпись плитки «Ответить за 5 дней»: «ближайший срок — завтра, 18 ноября».
/// Срок может быть уже в прошлом или его может не быть совсем.
fn nearest_due_phrase(due: Option<NaiveDate>, today: NaiveDate) -> String {
    let Some(due) = due else { return "сроков ответа сейчас нет".into() };
    let date = format::date_words(due);
    match (due - today).num_days() {
        d if d < 0 => format!("самый ранний срок вышел {date}"),
        0 => "ближайший срок — сегодня".into(),
        1 => format!("ближайший срок — завтра, {date}"),
        _ => format!("ближайший срок — {date}"),
    }
}

fn address_or_none(address: Option<&str>) -> String {
    match address.map(str::trim) {
        Some(a) if !a.is_empty() => address_short(a),
        _ => "адрес не указан".into(),
    }
}

/// Адрес для строки списка, как в макетах: без «д.» и с тире в диапазоне домов.
/// «ул. Кирова, д. 57-63» → «ул. Кирова, 57–63».
fn address_short(address: &str) -> String {
    let s = address.replace(", д. ", ", ").replace(", д.", ", ");
    let chars: Vec<char> = s.chars().collect();
    let digit_at = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(char::is_ascii_digit);
    chars.iter().enumerate().map(|(i, &c)| if c == '-' && digit_at(i.checked_sub(1)) && digit_at(Some(i + 1)) { '–' } else { c }).collect()
}

/// Текст ошибки с точкой в конце, чтобы после него можно было продолжить фразой.
fn sentence(text: &str) -> String {
    let text = text.trim_end();
    if text.ends_with(['.', '!', '?', '…']) { text.to_string() } else { format!("{text}.") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, d).unwrap()
    }

    fn day_with(overdue: i64, today: i64, tomorrow: i64) -> OverviewDay {
        OverviewDay { visits: 0, visits_km: None, deadlines_overdue: overdue, deadlines_today: today, deadlines_tomorrow: tomorrow, next_deadline: None }
    }

    fn deadline(days: i32) -> DeadlineItem {
        DeadlineItem {
            date: date(17 + days as u32),
            kind: DeadlineKind::CitizenReply,
            appeal_id: Some(1),
            prescription_id: None,
            house_id: None,
            address: None,
            assignee: Some(1),
            title: None,
            demo: None,
            overdue: false,
            days,
        }
    }

    fn counts(uk_overdue: i64, uk_waiting: i64) -> Counts {
        Counts { open: 0, reply_overdue: 0, reply_soon: 0, urgent: 0, uk_overdue, uk_waiting }
    }

    #[test]
    fn compare_with_last_year() {
        assert_eq!(compare_phrase(599, 377), (Trend::Up, "на 59\u{a0}% больше, чем год назад (377)".to_string()));
        assert_eq!(compare_phrase(88, 100), (Trend::Down, "на 12\u{a0}% меньше, чем год назад (100)".to_string()));
        assert_eq!(compare_phrase(100, 100).1, "столько же, сколько год назад (100)");
        assert_eq!(compare_phrase(1001, 1000), (Trend::Same, "почти столько же, сколько год назад (1\u{a0}000)".to_string()));
        assert_eq!(compare_phrase(12, 0), (Trend::Same, "год назад за эти дни обращений не было".to_string()));
        assert_eq!(compare_phrase(0, 0).1, "как и год назад, обращений не было");
        assert_eq!(compare_phrase(0, 40), (Trend::Down, "на 100\u{a0}% меньше, чем год назад (40)".to_string()));
    }

    #[test]
    fn nearest_reply_due() {
        assert_eq!(nearest_due_phrase(Some(date(18)), date(17)), "ближайший срок — завтра, 18 ноября");
        assert_eq!(nearest_due_phrase(Some(date(17)), date(17)), "ближайший срок — сегодня");
        assert_eq!(nearest_due_phrase(Some(date(24)), date(17)), "ближайший срок — 24 ноября");
        assert_eq!(nearest_due_phrase(Some(date(14)), date(17)), "самый ранний срок вышел 14 ноября");
        assert_eq!(nearest_due_phrase(None, date(17)), "сроков ответа сейчас нет");
    }

    #[test]
    fn deadlines_row() {
        assert_eq!(deadlines_title(&day_with(2, 6, 1)), "Просрочено: 2");
        assert_eq!(deadlines_title(&day_with(0, 6, 1)), "Сегодня: 6 сроков");
        assert_eq!(deadlines_title(&day_with(0, 1, 0)), "Сегодня: 1 срок");
        assert_eq!(deadlines_title(&day_with(0, 0, 1)), "1 срок завтра");
        assert_eq!(deadlines_title(&day_with(0, 0, 3)), "3 срока завтра");
        assert_eq!(deadlines_title(&day_with(0, 0, 0)), "Сроков на сегодня и завтра нет");
        assert_eq!(next_deadline_prefix(&day_with(0, 6, 1), &deadline(0)), "");
        assert_eq!(next_deadline_prefix(&day_with(0, 0, 1), &deadline(1)), "");
        assert_eq!(next_deadline_prefix(&day_with(2, 0, 1), &deadline(1)), "завтра: ");
        assert_eq!(next_deadline_prefix(&day_with(2, 6, 1), &deadline(0)), "сегодня: ");
        assert_eq!(next_deadline_prefix(&day_with(0, 0, 0), &deadline(3)), "20 ноября: ");
        assert_eq!(deadline_label(DeadlineKind::Knm), "проверка");
        assert_eq!(deadline_label(DeadlineKind::CitizenReply), "ответ заявителю");
    }

    #[test]
    fn visits_and_requests() {
        let mut day = day_with(0, 0, 0);
        assert_eq!(visits_row(&day).0, "Выездов нет");
        day.visits = 6;
        day.visits_km = Some(19.4);
        assert_eq!(visits_row(&day), ("6 выездов".to_string(), "около 19 км".to_string()));
        day.visits = 1;
        day.visits_km = Some(0.2);
        assert_eq!(visits_row(&day), ("1 выезд".to_string(), "меньше километра".to_string()));
        assert_eq!(uk_row(&counts(0, 0)).0, "Запросов в УК нет");
        assert_eq!(uk_row(&counts(0, 1)).0, "Ждём ответа по 1 запросу");
        assert_eq!(uk_row(&counts(0, 5)).0, "Ждём ответа по 5 запросам");
        assert_eq!(uk_row(&counts(2, 3)), ("УК не ответила в срок: 2".to_string(), "ещё ждём ответа по 3 запросам".to_string()));
    }

    #[test]
    fn addresses() {
        assert_eq!(address_short("ул. Кирова, д. 59"), "ул. Кирова, 59");
        assert_eq!(address_short("ул. Мариупольская, д. 2-12"), "ул. Мариупольская, 2–12");
        assert_eq!(address_short("пр-кт. Советский, д. 238А"), "пр-кт. Советский, 238А");
        assert_eq!(address_short("мкр. Чкаловск"), "мкр. Чкаловск");
        assert_eq!(address_or_none(Some("  ")), "адрес не указан");
        assert_eq!(address_or_none(None), "адрес не указан");
        assert_eq!(sentence("Ошибка сервера: 500"), "Ошибка сервера: 500.");
        assert_eq!(sentence("Сервер не отвечает."), "Сервер не отвечает.");
    }
}
