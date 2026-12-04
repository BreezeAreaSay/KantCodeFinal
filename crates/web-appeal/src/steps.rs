//! Путь обращения: пять шагов вместо двух плашек статусов.
use chrono::NaiveDate;
use dto::{AppealDetail, CitizenStatus, EventType, UkStatus};
use inspector_web_ui::prelude::*;

use crate::model::{Appeal, date_words_year, last_event};

/// Шаг пути: пройденный закрашен, текущий обведён, просроченный обведён красным.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Step {
    pub title: &'static str,
    pub text: String,
    pub done: bool,
    pub now: bool,
    pub late: bool,
}

/// Собирает путь из состояния обращения и журнала. `None` — состояние не считалось (старое обращение из выгрузки):
/// о запросах и ответах по нему ничего не известно, и рисовать путь не из чего.
pub(crate) fn path(a: &AppealDetail, today: Option<NaiveDate>) -> Option<Vec<Step>> {
    let s = a.state.as_ref()?;
    let open = a.is_open;
    let short = format::date_short;
    let step = |title, text: String, done, late| Step { title, text, done, now: false, late: late && open };

    let request = match s.uk_status {
        UkStatus::NoRequest => step("Запрос в УК", "не отправлен".into(), false, false),
        UkStatus::LetterSent => step("Запрос в УК", "направлено письмо".into(), true, false),
        _ => {
            let sent = last_event(a, EventType::UkRequestSent).map(|e| format!("отправлен {}", short(e.date)));
            step("Запрос в УК", sent.unwrap_or_else(|| "отправлен".into()), true, false)
        }
    };

    let due = s.uk_due.map(short);
    let (text, done, late) = match s.uk_status {
        UkStatus::NoRequest => ("3 рабочих дня".to_string(), false, false),
        UkStatus::LetterSent => ("ответа не ждём".to_string(), true, false),
        UkStatus::Waiting => (due.map(|d| format!("ждём до {d}")).unwrap_or_else(|| "ждём".into()), false, false),
        UkStatus::Overdue => (due.map(|d| format!("срок вышел {d}")).unwrap_or_else(|| "срок вышел".into()), false, true),
        UkStatus::Fixed => ("устранено".to_string(), true, false),
        UkStatus::NotFixed => ("не устранено".to_string(), true, false),
    };
    // назначенная проверка — продолжение разговора с УК, отдельного шага у неё нет
    let text = match s.knm_date.map(|d| format!("проверка {}", short(d))) {
        Some(knm) if s.uk_status == UkStatus::NoRequest => knm,
        Some(knm) => format!("{text}, {knm}"),
        None => text,
    };
    let answer = step("Ответ УК", text, done, late);

    let overdue = s.days_left < 0;
    let citizen = match s.citizen_status {
        CitizenStatus::NoAnswer if overdue && open => step("Ответ заявителю", format!("срок вышел {}", short(s.reply_due)), false, true),
        CitizenStatus::NoAnswer => step("Ответ заявителю", format!("до {}", format::date_words(s.reply_due)), false, false),
        CitizenStatus::Interim => step("Ответ заявителю", "промежуточный".into(), false, overdue),
        CitizenStatus::Final => step("Ответ заявителю", "итоговый".into(), true, false),
    };

    let closed_on = last_event(a, EventType::Closed).filter(|_| !open).map(|e| date_words_year(e.date, today)).unwrap_or_default();
    let mut steps = vec![
        step("Поступило", date_words_year(a.received, today), true, false),
        request,
        answer,
        citizen,
        step("Закрыто", closed_on, !open, false),
    ];
    // текущий шаг — первый непройденный; у закрытого обращения текущего нет
    if open && let Some(current) = steps.iter_mut().find(|s| !s.done) {
        current.now = true;
    }
    Some(steps)
}

#[component]
pub(crate) fn Steps(appeal: Appeal) -> impl IntoView {
    let app = use_app();
    move || {
        path(&appeal, app.today()).map(|steps| {
            view! {
                <ol class="steps" aria-label="Путь обращения">
                    {steps.into_iter().map(|s| {
                        let mut class = String::from("step");
                        for (on, name) in [(s.done, " step--done"), (s.now, " step--now"), (s.late, " step--late")] {
                            if on {
                                class.push_str(name);
                            }
                        }
                        view! { <li class=class aria-current=s.now.then_some("step")><b>{s.title}</b>{s.text}</li> }
                    }).collect_view()}
                </ol>
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dto::{AppealEvent, AppealProblem, AppealState, Severity};
    use serde_json::json;

    fn date(d: u32, m: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    fn appeal(uk: UkStatus, citizen: CitizenStatus) -> AppealDetail {
        AppealDetail {
            id: 1,
            received: date(20, 10),
            source: "ПОС".into(),
            subject: None,
            topic: None,
            address: None,
            apartment: None,
            applicant: None,
            description: String::new(),
            answer: None,
            is_open: true,
            assignee: Some(1),
            stage: dto::AppealStage::Inspector,
            problem: AppealProblem {
                code: "roof_leak".into(),
                label: "Протечка кровли".into(),
                severity: Severity(3),
                norm_days: Some(1),
                norm_text: String::new(),
                norm_verified: true,
                norm_source: String::new(),
                apartment: true,
                matched_by: "текст".into(),
                matched_fragment: String::new(),
                determined_by: None,
                about: None,
            },
            state: Some(AppealState {
                score: 100,
                severity: Severity(3),
                severity_label: "авария".into(),
                days_left: 2,
                reply_due: date(19, 11),
                inspect_due: date(14, 11),
                inspect_days_left: -3,
                reasons: vec![],
                uk_status: uk,
                citizen_status: citizen,
                uk_due: None,
                knm_date: None,
                chain: Default::default(),
                prescription_number: None,
                prescription_deadline: None,
                prescription_check: None,
            }),
            hints: vec![],
            events: vec![],
            house: None,
            house_timeline: vec![],
            related_open: vec![],
            next_step: None,
            personal_data_found: None,
        }
    }

    fn event(kind: EventType, on: NaiveDate) -> AppealEvent {
        AppealEvent { id: 1, r#type: kind, title: String::new(), payload: json!({}), author: Some(1), date: on, due_date: None }
    }

    fn marks(steps: &[Step]) -> String {
        steps.iter().map(|s| if s.late { 'L' } else if s.now { 'N' } else if s.done { 'D' } else { '.' }).collect()
    }

    #[test]
    fn fresh_appeal() {
        let steps = path(&appeal(UkStatus::NoRequest, CitizenStatus::NoAnswer), Some(date(17, 11))).unwrap();
        assert_eq!(marks(&steps), "DN...");
        let texts: Vec<&str> = steps.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["20 октября", "не отправлен", "3 рабочих дня", "до 19 ноября", ""]);
    }

    #[test]
    fn waiting_then_overdue_then_check() {
        let mut a = appeal(UkStatus::Waiting, CitizenStatus::NoAnswer);
        a.events.push(event(EventType::UkRequestSent, date(17, 11)));
        a.state.as_mut().unwrap().uk_due = Some(date(20, 11));
        let steps = path(&a, None).unwrap();
        assert_eq!(marks(&steps), "DDN..");
        assert_eq!(steps[1].text, "отправлен 17.11");
        assert_eq!(steps[2].text, "ждём до 20.11");

        a.state.as_mut().unwrap().uk_status = UkStatus::Overdue;
        let steps = path(&a, None).unwrap();
        assert_eq!(marks(&steps), "DDL..");
        assert!(steps[2].now);

        let s = a.state.as_mut().unwrap();
        s.uk_status = UkStatus::NotFixed;
        s.knm_date = Some(date(24, 11));
        let steps = path(&a, None).unwrap();
        assert_eq!(marks(&steps), "DDDN.");
        assert_eq!(steps[2].text, "не устранено, проверка 24.11");
    }

    #[test]
    fn answered_and_closed() {
        let mut a = appeal(UkStatus::NotFixed, CitizenStatus::Final);
        assert_eq!(marks(&path(&a, None).unwrap()), "DDDDN");
        a.is_open = false;
        a.events.push(event(EventType::Closed, date(17, 11)));
        let steps = path(&a, None).unwrap();
        assert_eq!(marks(&steps), "DDDDD");
        assert_eq!(steps[4].text, "17 ноября");
    }

    #[test]
    fn reply_overdue_and_no_state() {
        let mut a = appeal(UkStatus::Waiting, CitizenStatus::NoAnswer);
        a.state.as_mut().unwrap().days_left = -3;
        let steps = path(&a, None).unwrap();
        assert_eq!(marks(&steps), "DDNL.");
        assert_eq!(steps[3].text, "срок вышел 19.11");
        a.state = None;
        assert!(path(&a, None).is_none());
    }
}
