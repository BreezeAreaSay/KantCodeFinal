# Правила для экранов интерфейса

Интерфейс написан на Rust: Leptos 0.8 (отрисовка в браузере, WebAssembly), сборка — trunk. Каждый экран — отдельный пакет `crates/web-*`: библиотека с компонентом экрана и программа `preview`, которая показывает этот экран в оболочке. Общие вещи лежат в `crates/web-ui`, типы ответов сервера — в `crates/dto`, оформление — в `design/`.

## Откуда брать дизайн

- `design/my-day.html`, `design/appeal.html`, `design/load.html` — утверждаемые макеты. Откройте их и перенесите разметку: классы в Rust те же самые.
- `design/styles/tokens.css` — цвета и размеры, `design/styles/app.css` — все общие классы. Эти два файла не меняйте. Классы, нужные только вашему экрану, кладите в свой файл `design/styles/screens/ИМЯ.css` (например `screens/home.css`) и подключите его в `index.html` своего пакета строкой `<link data-trunk rel="css" href="../../design/styles/screens/ИМЯ.css">`. Цвета и размеры в нём — только через переменные из `tokens.css`. Сначала ищите готовый класс в `app.css`: свой заводите, только если подходящего нет.
- Значки: `<Icon name="mail"/>`, имена — из `design/icons.svg` (идентификаторы `i-имя`). Нужного значка нет — возьмите ближайший по смыслу, новых не рисуйте.

## Главное правило: без перегруза

Прежняя версия была перегружена, поэтому её переделывают. На каждом экране:

1. **Одно главное действие.** Одна кнопка `.btn--primary` на экран или окно. Остальное — обычные кнопки, меню «Другое действие» или ссылки.
2. **Цвет только у состояния и у кликабельного.** Срочность и сроки — точка `.dot--*` или плашка `.chip--*` рядом с текстом; сам текст остаётся цвета текста. Синий — только ссылки, главная кнопка и ряд графика. Никаких цветных заголовков и рамок «для красоты».
3. **Подробности по запросу.** В списке у строки — заголовок, одна строка пояснения и одно значение справа. Всё остальное — в карточке, во вкладке или под «Показать ещё».
4. **Числа выровнены.** В столбцах — класс `.num` или `.r`; крупные числа плиток — без него.
5. **Пустые и переходные состояния написаны словами:** что здесь будет и что сделать. «Загрузка…» только при первой загрузке; при обновлении старые данные остаются на месте (можно приглушить классом `.is-stale`).
6. **Тексты по-русски, как в макетах:** с маленькой буквы в плашках, без канцелярита, без слова «данные» там, где можно назвать вещь. Предписания всегда с `<DemoTag/>`: они выдуманы.
7. **Клавиатура:** всё кликабельное — `<a>` или `<button>`, фокус виден, окна закрываются по Esc.

Ширина: проверяйте на 1440 и 1280; на 1100 ничего не должно вылезать за экран. Адаптация под планшеты и телефоны живёт в `design/styles/responsive.css` (ступени 2200, 1700, 1180, 1100, 900, 640, 380): новый экран проверяйте на 390 и 768 и, если ему нужна особая раскладка на узком экране, дописывайте правила туда, а не в `app.css`.

## Как устроен экран

```rust
use inspector_web_ui::prelude::*;          // leptos, api, use_query, Mutation, format, Icon, Modal, графики, dto, routes…
use dto::{QueueFilters, QueueResponse};

#[component]
pub fn HomePage() -> impl IntoView {
    let app = use_app();                                  // кто работает, справочники, «сегодня»
    set_crumbs(|| vec![Crumb::here("Мой день")]);          // путь в верхней строке
    let queue = use_query(                                // перезапросится при смене специалиста и после любого действия
        move || app.inspector.get(),
        |id| async move { api::get_with::<QueueResponse, _>("/api/queue", &QueueFilters { assignee: Some(id), ..Default::default() }).await },
    );
    view! {
        <main class="page">
            {move || match (queue.data.get(), queue.error.get()) {
                (Some(q), _) => view! { <p>{format::count(q.total, format::APPEALS)}</p> }.into_any(),
                (None, Some(e)) => view! { <ErrorBox message=e.message/> }.into_any(),
                _ => view! { <Loading/> }.into_any(),
            }}
        </main>
    }
}
```

- **Данные:** только `use_query`. Он хранит последние удачные данные (`.data`), ошибку (`.error`) и признак загрузки (`.loading`); ключ — замыкание, от которого зависит запрос.
- **Действия:** `let save = Mutation::new();` в теле компонента, затем в обработчике `save.run(async move { api::post::<dto::AppealDetail, _>(&url, &body).await }, move |_| { save.toaster.show("Запрос отмечен отправленным"); open.set(false); });`. После успеха все `use_query` на экране перечитываются сами. Кнопка: `disabled=move || save.busy.get()`, ошибка: `{move || save.error.get().map(|e| view! { <ErrorBox message=e/> })}`.
- **«Сегодня»** — `app.today()` (приходит с сервера, это 17.11.2026), не часы компьютера. Имя специалиста — `app.inspector_name(id)`, подпись тяжести — `app.severity_label(s)`.
- **Ссылки** — `<A href=routes::appeal(id)>`, адреса только из `routes`. Переход из кода — `leptos_router::hooks::use_navigate()`.
- **Окна** — `<Modal open=signal title="…">…</Modal>`; общие окна «Новое обращение» и «Загрузить выгрузку» открываются сигналами `app.new_appeal_open` и `app.import_open` (сами окна живут в `web-queue`).
- **Даты и числа** — функции из `format` (`date_words`, `date_short`, `count`, `number`, `days_left_short`, `reply_phrase`, `company_short`…). Не хватает — сделайте функцию у себя в пакете и назовите её в отчёте: её перенесут в общий код.
- **Графики** — `LineChart` и `BarChart` из `web-ui`. Свои не рисуйте.
- Всё, что экспортирует `web-ui`, перечислено в `crates/web-ui/src/lib.rs` (модуль `prelude`); прочитайте `ui.rs`, `query.rs`, `ctx.rs`, `format.rs` — они короткие.

## Leptos 0.8: что проверено в этом проекте

```rust
let (count, set_count) = signal(0);                 // или RwSignal::new(0)
let double = Memo::new(move |_| count.get() * 2);
Effect::new(move |_| { count.track(); /* … */ });
view! {
    <button class="btn" class:btn--primary=move || count.get() > 0 on:click=move |_| set_count.update(|n| *n += 1)>"Текст в кавычках"</button>
    <input class="input" prop:value=move || text.get() on:input=move |e| set_text.set(event_target_value(&e))/>
    <Show when=move || open.get() fallback=|| view! { <p>"закрыто"</p> }><p>"открыто"</p></Show>
    {move || items.get().into_iter().map(|it| view! { <li>{it.name}</li> }).collect_view()}
    {move || maybe.get().map(|v| view! { <b>{v}</b> })}
    <A href=routes::appeal(id) attr:class="row">"ссылка"</A>
    <svg class="icon"><use_ href="#i-mail"/></svg>
}
```

- Разные ветки `match`/`if` в `view!` приводятся к одному типу через `.into_any()`.
- Замыкание в разметке вызывается много раз: значения, которые оно отдаёт, клонируйте внутри (`let name = name.clone();`).
- Содержимое сигнала должно быть `Send + Sync`: типы из `dto`, строки, числа — можно; `Rc`, `JsValue`, замыкания — нельзя (для них `StoredValue::new_local` или `NodeRef`).
- **`use_context`, `use_app()`, `Mutation::new()`, `use_toaster()`, `use_navigate()` вызываются только в теле компонента**, не в обработчиках и не после `await`: там контекста уже нет. Возьмите ручку заранее и перенесите в замыкание (`App`, `Mutation`, `Toaster`, `Query` — `Copy`).
- Параметры адреса: `let params = leptos_router::hooks::use_params_map(); let id = move || params.read().get("id").and_then(|v| v.parse::<i64>().ok());`
- Асинхронный код вне `use_query`/`Mutation`: `leptos::task::spawn_local(async move { … })`; в сигналы после `await` пишите через `try_set`/`try_update`.
- Ссылка на элемент: `let el = NodeRef::<leptos::html::Div>::new();` → `<div node_ref=el>`; `el.get()` даёт элемент после отрисовки.
- Незнакомый API ищите в исходниках: `/tmp/kant-t137/tools/rust/cargo/registry/src/*/leptos-0.8*/`, `leptos_router-0.8*/`, `reactive_graph-*/`, `tachys-*/`.

## Сборка и проверка

Перед каждой командой:

```
export RUSTUP_HOME=/tmp/kant-t137/tools/rust/rustup CARGO_HOME=/tmp/kant-t137/tools/rust/cargo \
       PATH=/tmp/kant-t137/tools/rust/cargo/bin:$PATH CARGO_TARGET_DIR=/tmp/kant-t137/target-web
```

- Проверка кода: `cargo check -p inspector-web-ИМЯ --target wasm32-unknown-unknown`, затем `cargo clippy -p inspector-web-ИМЯ --target wasm32-unknown-unknown -- -D warnings`.
- Предпросмотр: из папки своего пакета `trunk serve --port ПОРТ --address 127.0.0.1 --proxy-backend http://127.0.0.1:8000/api/ --no-autoreload --dist /tmp/kant-t137/preview/ИМЯ` (запустите в фоне, он пересобирает при сохранении; лог покажет ошибки компиляции). Сервер с данными уже работает на порту 8000 — не останавливайте его.
- Снимок: `/opt/node22/bin/node tools/dev/shot.mjs http://127.0.0.1:ПОРТ/ /tmp/kant-t137/preview/shots/ИМЯ-1440.png 1440 900 full` — печатает ошибки консоли; откройте картинку и посмотрите на неё. Шестой параметр — JavaScript, который выполнится перед снимком (нажать кнопку, сменить тему: `document.documentElement.dataset.theme='light'`).
- Каталог сборки общий на всех: «Blocking waiting for file lock» значит, что собирает сосед, — подождите. Собирайте только свой пакет (`-p`), не всё рабочее пространство.
- В рабочем пространстве параллельно пишут другие экраны и сервер. Чужие пакеты не трогайте и не чините; общие файлы (`crates/web-ui`, `crates/dto`, `design/styles/tokens.css`, `design/styles/app.css`, `design/*.html`, `design/SCREENS.md`, корневой `Cargo.toml`) не меняйте. Нужна правка в общем коде или не хватает общего класса — обойдитесь у себя и опишите это в отчёте.
- База общая с сервером и соседями (PostgreSQL: `psql -h 127.0.0.1 -p 54329 -U kant -d inspector`). Действия проверяйте на своём временном обращении (создайте его через интерфейс или `POST /api/appeals`), а не на настоящих. В конце верните базу как была: в ней должно остаться 46 802 обращения и 0 действий, если вы ничего не добавляли. Что убрать не удалось — перечислите в отчёте.
- Ничего не коммитьте и не пушьте. Тексты обращений из базы не копируйте в файлы проекта.

Готово — это когда: `check` и `clippy` чистые, экран открыт в предпросмотре и снят на 1440 и 1280 в тёмной теме и хотя бы раз в светлой, в консоли нет ошибок, а основные действия экрана выполнены руками (скриптом в браузере) и дали нужный результат.
