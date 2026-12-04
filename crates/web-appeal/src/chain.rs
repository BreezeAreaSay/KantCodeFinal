//! «Цепочка проверок»: контрольное мероприятие, итог, предписания и проверки их исполнения одним списком.
//! Собирается из журнала обращения, поэтому длина цепочки не ограничена: «не исполнено» дописывает новое предписание.
use chrono::NaiveDate;
use dto::{AppealDetail, AppealEvent, EventType};
use inspector_web_ui::prelude::*;

use crate::model::payload_text;

/// Чем кончился шаг цепочки: от этого зависит цвет подписи.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    /// Ждём: назначено, предписание действует.
    Pending,
    /// Хорошо: нарушений нет, исполнено.
    Good,
    /// Плохо: нарушение, не исполнено.
    Bad,
}

/// Строка цепочки.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Link {
    pub date: NaiveDate,
    pub title: String,
    pub text: String,
    pub tone: Tone,
}

fn flag(e: &AppealEvent, key: &str) -> bool {
    e.payload.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}

/// Цепочка из журнала. Пусто — по обращению не назначали проверок.
pub(crate) fn links(a: &AppealDetail) -> Vec<Link> {
    let mut out: Vec<Link> = Vec::new();
    // последнее выданное предписание, по которому ещё нет итога: его строку дополнит итог проверки
    let mut open_prescription: Option<usize> = None;
    let mut planned: Option<usize> = None;
    for e in &a.events {
        match e.r#type {
            EventType::KnmPlanned => {
                let date = e.due_date.unwrap_or(e.date);
                out.push(Link { date, title: "Проверка назначена".into(), text: format!("на {}", format::date_short(date)), tone: Tone::Pending });
                planned = Some(out.len() - 1);
            }
            EventType::KnmDone => {
                let day = payload_text(e, "date").parse::<NaiveDate>().unwrap_or(e.date);
                let found = flag(e, "violation");
                // назначенная проверка и её итог — одна строка
                let note = payload_text(e, "note");
                let mut text = if found { "нарушение выявлено" } else { "нарушений не выявлено" }.to_string();
                if !note.is_empty() {
                    text = format!("{text}. {}", note.trim_end_matches('.'));
                }
                let link = Link { date: day, title: "Проверка проведена".into(), text, tone: if found { Tone::Bad } else { Tone::Good } };
                match planned.take() {
                    Some(i) => out[i] = link,
                    None => out.push(link),
                }
            }
            EventType::PrescriptionIssued => {
                let deadline = payload_text(e, "deadline").parse::<NaiveDate>().ok();
                let mut text = Vec::new();
                if !payload_text(e, "requirement").is_empty() {
                    text.push(payload_text(e, "requirement").trim_end_matches('.').to_string());
                }
                if let Some(d) = deadline {
                    text.push(format!("срок исполнения до {}", format::date_short(d)));
                }
                if let Some(d) = e.due_date.filter(|d| Some(*d) != deadline) {
                    text.push(format!("проверка {}", format::date_short(d)));
                }
                let number = payload_text(e, "number");
                out.push(Link {
                    date: e.date,
                    title: if number.is_empty() { "Предписание выдано".into() } else { format!("Предписание № {number} выдано") },
                    text: text.join(" · "),
                    tone: Tone::Pending,
                });
                open_prescription = Some(out.len() - 1);
            }
            EventType::PrescriptionChecked => {
                let day = payload_text(e, "date").parse::<NaiveDate>().unwrap_or(e.date);
                let fixed = flag(e, "fixed");
                let note = payload_text(e, "note");
                let mut text = if fixed { "предписание исполнено, нарушение устранено" } else { "предписание не исполнено" }.to_string();
                if !note.is_empty() {
                    text = format!("{text}. {}", note.trim_end_matches('.'));
                }
                // статус самого предписания — в его строке
                if let Some(i) = open_prescription.take() {
                    out[i].tone = if fixed { Tone::Good } else { Tone::Bad };
                }
                out.push(Link { date: day, title: "Проверка исполнения".into(), text, tone: if fixed { Tone::Good } else { Tone::Bad } });
            }
            _ => {}
        }
    }
    out
}

/// «Цепочка проверок» в карточке обращения; пока по обращению не было проверок, блока нет.
#[component]
pub(crate) fn Chain(appeal: std::sync::Arc<AppealDetail>) -> impl IntoView {
    let list = links(&appeal);
    if list.is_empty() {
        return ().into_any();
    }
    view! {
        <div>
            <div class="block__title">"Цепочка проверок"<span class="block__aside">{format!("шагов: {}", list.len())}</span></div>
            <ol class="tl chain">
                {list.into_iter().map(|l| {
                    let class = match l.tone {
                        Tone::Pending => "chain__step",
                        Tone::Good => "chain__step chain__step--good",
                        Tone::Bad => "chain__step chain__step--bad",
                    };
                    view! {
                        <li class=class>
                            <time>{format::date_short(l.date)}</time>
                            <div>
                                <div>{l.title}</div>
                                {(!l.text.is_empty()).then(|| view! { <div class="secondary">{l.text}</div> })}
                            </div>
                        </li>
                    }
                }).collect_view()}
            </ol>
        </div>
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn day(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    fn event(kind: EventType, on: NaiveDate, due: Option<NaiveDate>, payload: serde_json::Value) -> AppealEvent {
        AppealEvent { id: 1, r#type: kind, title: String::new(), payload, author: Some(1), date: on, due_date: due }
    }

    fn appeal(events: Vec<AppealEvent>) -> AppealDetail {
        let json = json!({
            "id": 1, "received": "2026-10-20", "source": "ПОС", "subject": null, "topic": null, "address": null, "apartment": null,
            "applicant": null, "description": "", "answer": null, "is_open": true, "assignee": 1, "stage": "inspector",
            "problem": {"code": "x", "label": "x", "severity": 1, "norm_days": null, "norm_text": "", "norm_verified": true,
                        "norm_source": "", "apartment": false, "matched_by": "тема", "matched_fragment": "", "determined_by": null, "about": null},
            "state": null, "hints": [], "events": [], "house": null, "house_timeline": [], "related_open": [], "next_step": null
        });
        let mut a: AppealDetail = serde_json::from_value(json).expect("карточка");
        a.events = events;
        a
    }

    #[test]
    fn chain_grows_with_each_cycle() {
        assert!(links(&appeal(vec![])).is_empty());
        let a = appeal(vec![
            event(EventType::KnmPlanned, day(11, 5), Some(day(11, 8)), json!({"date": "2026-11-08"})),
            event(EventType::KnmDone, day(11, 8), None, json!({"violation": true, "date": "2026-11-08"})),
            event(
                EventType::PrescriptionIssued,
                day(11, 8),
                Some(day(11, 15)),
                json!({"number": "12", "requirement": "Починить кровлю", "deadline": "2026-11-15", "check_date": "2026-11-15"}),
            ),
            event(EventType::PrescriptionChecked, day(11, 15), None, json!({"fixed": false, "date": "2026-11-15"})),
            event(
                EventType::PrescriptionIssued,
                day(11, 15),
                Some(day(11, 29)),
                json!({"number": "13", "requirement": "Починить кровлю", "deadline": "2026-11-29"}),
            ),
        ]);
        let list = links(&a);
        let titles: Vec<&str> = list.iter().map(|l| l.title.as_str()).collect();
        // назначенная проверка и её итог — одна строка
        assert_eq!(
            titles,
            ["Проверка проведена", "Предписание № 12 выдано", "Проверка исполнения", "Предписание № 13 выдано"]
        );
        let tones: Vec<Tone> = list.iter().map(|l| l.tone).collect();
        assert_eq!(tones, [Tone::Bad, Tone::Bad, Tone::Bad, Tone::Pending]);
        assert_eq!(list[1].text, "Починить кровлю · срок исполнения до 15.11");
    }

    #[test]
    fn planned_knm_waits() {
        let a = appeal(vec![event(EventType::KnmPlanned, day(11, 5), Some(day(11, 20)), json!({"date": "2026-11-20"}))]);
        let list = links(&a);
        assert_eq!((list[0].title.as_str(), list[0].text.as_str(), list[0].tone), ("Проверка назначена", "на 20.11", Tone::Pending));
    }
}
