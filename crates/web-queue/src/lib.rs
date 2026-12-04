//! Очередь обращений (левая колонка экрана «Обращения») и два общих окна: «Новое обращение» и «Загрузить выгрузку».
//!
//! Экран «Обращения» собирается из [`QueuePanel`] и карточки обращения; [`GlobalModals`] ставится один раз в корне
//! приложения, рядом с маршрутами.
mod import;
mod new_appeal;
mod queue;
mod text;

use import::ImportModal;
use inspector_web_ui::prelude::*;
use new_appeal::NewAppealModal;

pub use queue::QueuePanel;

/// Общие окна «Новое обращение» и «Загрузить выгрузку»: рисуются один раз в корне приложения,
/// открываются сигналами `app.new_appeal_open` и `app.import_open`.
#[component]
pub fn GlobalModals() -> impl IntoView {
    view! {
        <NewAppealModal/>
        <ImportModal/>
    }
}
