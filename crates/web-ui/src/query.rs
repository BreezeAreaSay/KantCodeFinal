//! Данные с сервера на экране: загрузка, перезапрос после действий, сообщения.
//!
//! Правило простое: после любого действия инспектора вызывается [`Refresher::refresh`], и всё, что сейчас на экране,
//! перечитывается с сервера. Пока идёт перезапрос, старые данные остаются на месте — экран не мигает.
use crate::api::ApiError;
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::future::Future;

/// Счётчик «данные изменились»: его увеличение перезапускает все запросы на экране.
#[derive(Clone, Copy)]
pub struct DataVersion(pub RwSignal<u32>);

/// Ручка «обновить всё на экране». Берётся в теле компонента (`use_refresher()`), вызывается где угодно:
/// в обработчике нажатия или после ответа сервера. Контекст в обработчиках недоступен, поэтому ручку берут заранее.
#[derive(Clone, Copy)]
pub struct Refresher(Option<RwSignal<u32>>);

pub fn use_refresher() -> Refresher {
    Refresher(use_context::<DataVersion>().map(|v| v.0))
}

impl Refresher {
    /// Данные на сервере изменились: все [`use_query`] на экране перечитают своё.
    pub fn refresh(&self) {
        if let Some(v) = self.0 {
            v.try_update(|n| *n += 1);
        }
    }
}

/// Результат запроса: последние удачные данные, ошибка последней попытки и признак «идёт загрузка».
pub struct Query<T: Send + Sync + 'static> {
    pub data: RwSignal<Option<T>>,
    pub error: RwSignal<Option<ApiError>>,
    pub loading: RwSignal<bool>,
    reload: RwSignal<u32>,
}

impl<T: Send + Sync + 'static> Clone for Query<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: Send + Sync + 'static> Copy for Query<T> {}

impl<T: Send + Sync + 'static> Query<T> {
    /// Перечитать именно этот запрос.
    pub fn refetch(&self) {
        self.reload.update(|n| *n += 1);
    }

    /// Данные ещё ни разу не пришли: показываем «Загрузка…», а не пустой экран.
    pub fn first_load(&self) -> bool {
        self.loading.get() && self.data.with(Option::is_none)
    }
}

/// Запрос, который сам перезапускается, когда меняется `key` (номер обращения, фильтры) или данные на сервере.
///
/// ```ignore
/// let appeal = use_query(move || id.get(), |id| async move { api::get::<AppealDetail>(&format!("/api/appeals/{id}")).await });
/// ```
pub fn use_query<K, T, F, Fut>(key: impl Fn() -> K + 'static, fetch: F) -> Query<T>
where
    K: 'static,
    T: Send + Sync + 'static,
    F: Fn(K) -> Fut + 'static,
    Fut: Future<Output = Result<T, ApiError>> + 'static,
{
    let data = RwSignal::new(None);
    let error = RwSignal::new(None);
    let loading = RwSignal::new(true);
    let reload = RwSignal::new(0u32);
    let version = use_context::<DataVersion>();
    let seq = StoredValue::new(0u32);
    Effect::new(move |_| {
        let k = key();
        reload.track();
        if let Some(DataVersion(v)) = version {
            v.track();
        }
        let id = seq.get_value().wrapping_add(1);
        seq.set_value(id);
        loading.set(true);
        let fut = fetch(k);
        spawn_local(async move {
            let res = fut.await;
            // ответ устарел (ключ уже другой) или экран закрыт — выбрасываем
            if seq.try_get_value() != Some(id) {
                return;
            }
            match res {
                Ok(v) => {
                    data.try_set(Some(v));
                    error.try_set(None);
                }
                Err(e) => {
                    error.try_set(Some(e));
                }
            }
            loading.try_set(false);
        });
    });
    Query { data, error, loading, reload }
}

/// Действие, меняющее данные: держит «идёт сохранение» и текст ошибки, после успеха обновляет экран.
/// Создаётся в теле компонента.
#[derive(Clone, Copy)]
pub struct Mutation {
    pub busy: RwSignal<bool>,
    pub error: RwSignal<Option<String>>,
    pub refresher: Refresher,
    pub toaster: Toaster,
}

impl Default for Mutation {
    fn default() -> Self {
        Self::new()
    }
}

impl Mutation {
    pub fn new() -> Self {
        Mutation { busy: RwSignal::new(false), error: RwSignal::new(None), refresher: use_refresher(), toaster: use_toaster() }
    }

    /// Выполнить запрос. При успехе все данные на экране перечитываются и вызывается `on_ok`.
    pub fn run<T: 'static>(&self, fut: impl Future<Output = Result<T, ApiError>> + 'static, on_ok: impl FnOnce(T) + 'static) {
        if self.busy.get_untracked() {
            return;
        }
        let (busy, error, refresher) = (self.busy, self.error, self.refresher);
        busy.set(true);
        error.set(None);
        spawn_local(async move {
            match fut.await {
                Ok(v) => {
                    refresher.refresh();
                    busy.try_set(false);
                    on_ok(v);
                }
                Err(e) => {
                    error.try_set(Some(e.message));
                    busy.try_set(false);
                }
            }
        });
    }
}

/// Короткое сообщение внизу экрана: «Запрос отмечен отправленным».
#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub id: u32,
    pub text: String,
}

#[derive(Clone, Copy)]
pub struct Toasts(pub RwSignal<Vec<Toast>>);

/// Ручка для сообщений. Берётся в теле компонента (`use_toaster()`), вызывается где угодно.
#[derive(Clone, Copy)]
pub struct Toaster(Option<RwSignal<Vec<Toast>>>);

pub fn use_toaster() -> Toaster {
    Toaster(use_context::<Toasts>().map(|t| t.0))
}

impl Toaster {
    /// Показать сообщение на четыре секунды.
    pub fn show(&self, text: impl Into<String>) {
        let Some(list) = self.0 else { return };
        let id = (js_sys::Math::random() * 1e9) as u32;
        list.try_update(|l| l.push(Toast { id, text: text.into() }));
        spawn_local(async move {
            gloo_timers::future::TimeoutFuture::new(4000).await;
            list.try_update(|l| l.retain(|t| t.id != id));
        });
    }
}
