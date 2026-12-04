//! Окно «Загрузить выгрузку»: файл с обращениями читается в браузере и уходит на сервер как есть.
use dto::{ImportQuery, ImportResponse, QueueItem};
use inspector_web_ui::prelude::*;
use leptos::html;
use wasm_bindgen_futures::JsFuture;

/// Больше сервер не примет: проверяем до чтения файла в память.
const MAX_BYTES: f64 = 50.0 * 1024.0 * 1024.0;

/// Файл целиком в байты.
async fn read_file(file: web_sys::File) -> Result<Vec<u8>, ApiError> {
    let buffer = JsFuture::from(file.array_buffer())
        .await
        .map_err(|_| ApiError { status: 0, message: "Файл не прочитался. Выберите его ещё раз.".to_string() })?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

/// Главная строка итога: сколько добавлено и куда.
fn headline(r: &ImportResponse) -> String {
    if r.added == 0 {
        return "Новых обращений в файле нет".to_string();
    }
    let added = format!("Добавлено {}", format::count(r.added, format::APPEALS));
    match (r.opened, r.history) {
        (0, _) => format!("{added}: все сохранены для истории домов, в очередь не встало ни одно"),
        (_, 0) if r.added == 1 => format!("{added}: оно встало в очередь"),
        (_, 0) => format!("{added}: все встали в очередь"),
        (opened, history) => format!("{added}: в очередь встало {}, для истории домов сохранено {}", format::number(opened), format::number(history)),
    }
}

/// Строка-ссылка на добавленное обращение.
fn top_row(app: App, it: QueueItem) -> impl IntoView {
    let here = routes::here();
    let address = it.address.as_deref().map(format::address_short).unwrap_or_else(|| "адрес не указан".to_string());
    let meta = match it.assignee {
        Some(a) => format!("{address} · {}", app.inspector_name(a)),
        None => address,
    };
    view! {
        <li>
            <a class="row" href=move || routes::with_back(&routes::appeal(it.id), &here.get()) on:click=move |_| app.import_open.set(false)>
                <div class="row__title"><SeverityDot severity=it.severity.get() label=it.severity_label/><span>{it.problem.label}</span></div>
                <div class="row__meta">{meta}</div>
                <div class="row__side"><DueChip days=i64::from(it.days_left)/><Icon name="chevron-right"/></div>
            </a>
        </li>
    }
}

/// Окно «Загрузить выгрузку». Открывается сигналом `app.import_open`.
#[component]
pub(crate) fn ImportModal() -> impl IntoView {
    let app = use_app();
    let open = app.import_open;
    let send = Mutation::new();
    // имя отправленного файла и ответ сервера
    let done = RwSignal::new(None::<(String, ImportResponse)>);
    let sending = RwSignal::new(String::new());
    let input = NodeRef::<html::Input>::new();

    // закрытое окно в следующий раз начинает с выбора файла
    Effect::new(move |_| {
        if !open.get() {
            if done.with_untracked(Option::is_some) {
                done.set(None);
            }
            if send.error.with_untracked(Option::is_some) {
                send.error.set(None);
            }
        }
    });

    let browse = move || {
        if let Some(el) = input.get_untracked() {
            el.click();
        }
    };
    let on_file = move |_| {
        let Some(el) = input.get_untracked() else { return };
        let file = el.files().and_then(|list| list.get(0));
        // поле очищаем: тот же файл можно будет выбрать ещё раз
        el.set_value("");
        let Some(file) = file else { return };
        if send.busy.get_untracked() {
            return;
        }
        if file.size() > MAX_BYTES {
            send.error.set(Some("Файл больше 50 МБ: разделите выгрузку на части.".to_string()));
            return;
        }
        let name = file.name();
        sending.set(name.clone());
        let url = format!("/api/import{}", api::query_string(&ImportQuery { filename: name.clone() }));
        send.run(
            async move {
                let bytes = read_file(file).await?;
                api::post_bytes::<ImportResponse>(&url, &bytes).await
            },
            move |result| {
                done.try_set(Some((name, result)));
            },
        );
    };

    view! {
        <Modal open=open title="Загрузить выгрузку" footer=move || view! {
            {move || if done.with(Option::is_some) {
                view! {
                    <button class="btn" on:click=move |_| { done.set(None); browse(); }>"Загрузить ещё файл"</button>
                    <button class="btn btn--primary" on:click=move |_| open.set(false)>"Готово"</button>
                }.into_any()
            } else {
                view! { <button class="btn" on:click=move |_| open.set(false)>"Отмена"</button> }.into_any()
            }}
        }>
            <input type="file" accept=".parquet,.csv,.xlsx" hidden node_ref=input on:change=on_file/>
            {move || match done.get() {
                Some((name, r)) => view! {
                    <div class="vstack">
                        <div>
                            <div class="card__title">{headline(&r)}</div>
                            <div class="card__note">{name}</div>
                        </div>
                        <dl class="kv">
                            <dt>"Строк в файле"</dt><dd class="num">{format::number(r.rows)}</dd>
                            <dt>"Уже были в базе"</dt><dd class="num">{format::number(r.duplicates)}</dd>
                            <dt>"Без текста"</dt><dd class="num">{format::number(r.no_text)}</dd>
                            <dt>"Без дома из реестра"</dt><dd class="num">{format::number(r.no_house)}</dd>
                        </dl>
                    </div>
                    {(!r.top.is_empty()).then(|| view! {
                        <div>
                            <div class="block__title">"Самые срочные из добавленных"</div>
                            <ul class="rows card import__top">{r.top.into_iter().map(|it| top_row(app, it)).collect_view()}</ul>
                        </div>
                    })}
                }.into_any(),
                None => view! {
                    <p class="secondary">"Обращения из файла встанут в очередь: каждому сразу определяются тип проблемы, приоритет и исполнитель. Те, что уже есть в базе, повторно не добавятся."</p>
                    <div class="hstack hstack--wrap">
                        <button class="btn btn--primary" disabled=move || send.busy.get() on:click=move |_| browse()>
                            <Icon name="upload"/>
                            {move || if send.busy.get() { format!("Загружаем {}…", sending.get()) } else { "Выбрать файл".to_string() }}
                        </button>
                        <span class="muted">".parquet, .csv или .xlsx · до 50 МБ и 20 000 строк"</span>
                    </div>
                    <p class="field__hint">
                        "Столбцы — как в выгрузке: обязателен description (текст обращения); если есть, читаются address, appeal_date, subject, subsubject, municipality, applicant_name и answer. Лишние столбцы пропускаются."
                    </p>
                    {move || send.error.get().map(|e| view! { <ErrorBox message=e/> })}
                }.into_any(),
            }}
        </Modal>
    }
}
