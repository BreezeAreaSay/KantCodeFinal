//! Карточка обращения — правая колонка экрана «Обращения»: здесь инспектор принимает решение и делает работу.
//!
//! Сверху вниз: шапка, один «следующий шаг» с главной кнопкой, путь обращения, текст заявителя, причины приоритета,
//! журнал; справа — дом и управляющая компания. Письма и короткие действия открываются в окнах.
//!
//! - [`head`] — шапка, «следующий шаг», меню «Другое действие», плашка закрытого обращения;
//! - [`steps`] — путь обращения из пяти шагов;
//! - [`chain`] — цепочка «проверка → предписание → проверка исполнения» из журнала;
//! - [`body`] — текст заявителя, причины приоритета, журнал;
//! - [`side`] — правая колонка про дом;
//! - [`letter`] — окно письма;
//! - [`actions`] — окна коротких действий;
//! - [`model`] — общие ручки карточки и мелкие помощники.
mod actions;
mod body;
mod chain;
mod head;
mod letter;
mod model;
mod side;
mod steps;

use dto::{AppealDetail, NextStepCode};
use inspector_web_ui::prelude::*;
use leptos::html;
use leptos_router::{NavigateOptions, hooks::query_signal_with_options};

use crate::model::{Appeal, Card};

/// Что показывать на месте карточки.
#[derive(Clone, Debug, PartialEq)]
enum Shown {
    /// Обращение не выбрано.
    Nothing,
    /// Первая загрузка: показать ещё нечего.
    Loading,
    Failed(String),
    Card,
}

/// Карточка обращения. `id` — номер из адреса; `None` — обращение не выбрано.
#[component]
pub fn AppealPanel(#[prop(into)] id: Signal<Option<i64>>) -> impl IntoView {
    let app = use_app();
    let query = use_query(
        move || id.get(),
        |id| async move {
            match id {
                Some(id) => api::get::<AppealDetail>(&format!("/api/appeals/{id}")).await.map(Some),
                None => Ok(None),
            }
        },
    );
    let card = Card::new(query);
    provide_context(card);
    let section = NodeRef::<html::Section>::new();

    let shown_id = Memo::new(move |_| card.appeal.with(|a| a.as_ref().map(|a| a.id)));
    // При смене номера старая карточка остаётся на экране приглушённой, пока не придёт новая.
    let stale = move || matches!((id.get(), shown_id.get()), (Some(want), Some(have)) if want != have);
    let shown = Memo::new(move |_| {
        let Some(want) = id.get() else { return Shown::Nothing };
        let loading = query.loading.get();
        match (shown_id.get(), query.error.get()) {
            (Some(have), _) if have == want => Shown::Card,
            (_, Some(e)) if !loading => Shown::Failed(e.message),
            (Some(_), _) => Shown::Card,
            _ => Shown::Loading,
        }
    });

    // Другое обращение: к началу карточки, всё развёрнутое свернуть, окна закрыть.
    Effect::new(move |before: Option<Option<i64>>| {
        let now = shown_id.get();
        if before.is_some_and(|b| b != now) {
            card.fold_all();
            card.close_windows();
            if let Some(el) = section.get_untracked() {
                el.set_scroll_top(0);
            }
        }
        now
    });
    let (action, clear_action) = query_signal_with_options::<NextStepCode>(
        "action",
        NavigateOptions { replace: true, scroll: false, ..Default::default() },
    );
    Effect::new(move |_| {
        let (Some(action), Some(appeal)) = (action.get(), card.appeal.get()) else { return };
        if id.get() != Some(appeal.id) {
            return;
        }
        // Ссылка из плана могла устареть, пока обращение обрабатывал другой инспектор.
        if app.can_edit_appeals() && model::can_act(&appeal)
            && appeal.next_step.as_ref().is_some_and(|step| step.code == action) {
            card.open(head::main_action(action).2);
        }
        clear_action.set(None);
    });
    // Окно закрылось — фокус возвращается туда, откуда его открыли.
    Effect::new(move |was_open: Option<bool>| {
        let open = card.letter_open.get() || card.action_open.get();
        if was_open == Some(true) && !open {
            request_animation_frame(move || card.restore_focus());
        }
        open
    });

    view! {
        <section class="detail" node_ref=section aria-label="Обращение">
            {move || match shown.get() {
                Shown::Nothing => view! { <EmptyState>"Выберите обращение в очереди слева"</EmptyState> }.into_any(),
                Shown::Loading => view! { <Loading text="Загружаем обращение…"/> }.into_any(),
                Shown::Failed(message) => view! { <div class="detail__in"><div class="detail__head"><ErrorBox message=message/></div></div> }.into_any(),
                Shown::Card => card.appeal.get().map(|appeal| view! {
                    <div class="detail__in" class:is-stale=stale><CardView appeal=appeal/></div>
                }).into_any(),
            }}
        </section>
        <letter::LetterWindow/>
        <actions::ActionWindow/>
    }
}

/// Раскладка карточки: шапка во всю ширину, слева работа, справа дом.
#[component]
fn CardView(appeal: Appeal) -> impl IntoView {
    let editable = use_app().can_edit_appeals();
    view! {
        <head::Head appeal=appeal.clone()/>
        <div class="stack detail__main">
            {editable.then(|| view! { <head::NextStep appeal=appeal.clone()/> })}
            <steps::Steps appeal=appeal.clone()/>
            <chain::Chain appeal=appeal.clone()/>
            <body::Text appeal=appeal.clone()/>
            <body::Why appeal=appeal.clone()/>
            <body::Journal appeal=appeal.clone()/>
        </div>
        <side::Side appeal=appeal/>
    }
}
