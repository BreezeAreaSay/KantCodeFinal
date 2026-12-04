//! Каждый тип на выдуманных данных: JSON разбирается в тип и пишется обратно тем же JSON.
//!
//! Примеры второй версии взяты из `docs/api.md`. Люди, адреса и компании здесь выдуманы.

mod support;

use chrono::NaiveDate;
use inspector_dto::*;
use serde_json::{Value, json};
use support::assert_roundtrip;

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

// ---------- заготовки JSON, из которых собираются большие ответы ----------

fn counts_json() -> Value {
    json!({"open": 21, "reply_overdue": 0, "reply_soon": 7, "urgent": 8, "uk_overdue": 1, "uk_waiting": 2})
}

/// Строка очереди из договора, с `brief`.
fn queue_item_json() -> Value {
    json!({
        "id": 45062, "received": "2026-10-20", "source": "ПОС", "address": "ул. Киевская, д. 103", "house_id": 8530,
        "territory": "Городской округ \"Город Калининград\"", "topic": "Отопление",
        "text": "Нет отопления в подъезде, телефоны УК не отвечают…",
        "problem": {"code": "no_heating", "label": "Нет отопления"},
        "score": 120, "severity": 3, "severity_label": "авария или угроза жизни", "days_left": 2, "reply_due": "2026-11-19",
        "inspect_due": "2026-10-25", "inspect_days_left": -23,
        "reasons": [
            {"code": "severity", "text": "Нет отопления: авария или угроза жизни", "points": 60},
            {"code": "norm", "text": "Норматив устранения — 1 сутки, с обращения прошло 28 дней", "points": 20},
            {"code": "reply", "text": "До срока ответа заявителю 2 дня", "points": 20},
            {"code": "season", "text": "Сейчас сезон, когда эта проблема опаснее всего", "points": 10},
            {"code": "prescription", "text": "По дому действует предписание по такому же нарушению, срок до 07.12.2026", "points": 10}
        ],
        "uk_status": "ждём ответ", "citizen_status": "нет ответа", "uk_due": "2026-11-19", "knm_date": null, "chain": "нет", "assignee": 11,
        "uk": {"inn": "3900000001", "name": "ООО \"Дом Плюс\""},
        "brief": {"kind": "state", "text": "Запрос в УК отправлен 14.11 · ждём до 19.11"}
    })
}

/// Строка очереди без дома, адреса, темы и исполнителя; балл с ручной поправкой вниз.
fn queue_item_bare_json() -> Value {
    json!({
        "id": 46001, "received": "2026-11-10", "source": "ввод вручную", "address": null, "house_id": null, "territory": null,
        "topic": null, "text": "Во дворе не убирают", "problem": {"code": "topic", "label": "Иное"},
        "score": -5, "severity": 0, "severity_label": "справочный вопрос", "days_left": -3, "reply_due": "2026-12-10",
        "inspect_due": "2026-12-05", "inspect_days_left": 18,
        "reasons": [{"code": "severity", "text": "Иное: справочный вопрос", "points": 15}, {"code": "manual", "text": "Приоритет изменён инспектором", "points": -20}],
        "uk_status": "нет запроса", "citizen_status": "промежуточный ответ", "uk_due": null, "knm_date": "2026-11-25", "chain": "предписание действует", "prescription_number": "ПР-7-1",
        "prescription_deadline": "2026-12-01", "prescription_check": "2026-12-02", "assignee": null,
        "uk": null, "brief": {"kind": "flag", "text": "Номер дома не указан"}
    })
}

fn house_summary_json() -> Value {
    json!({
        "id": 8530, "address": "ул. Киевская, д. 101-105", "territory": "Городской округ \"Город Калининград\"", "year_built": 1968,
        "lat": 54.6712, "lon": 20.5031, "registry_address": "ул. Киевская, д. 101-105", "aliases": ["ул. Киевская, д. 103", "ул. Киевская, д. 105"],
        "uk": {"inn": "3900000001", "name": "ООО \"Дом Плюс\"", "email": "uk@example.ru", "phone": null, "rating_score": 41, "rating_rank": 87,
               "source": "реестр лицензий; адрес: по диапазону"},
        "uk_note": "реестр лицензий; адрес: по диапазону",
        "management_history": [
            {"uk_inn": "3900000001", "uk_name": "ООО \"Дом Плюс\"", "start_date": "2021-03-01", "end_date": null, "excluded_date": null, "exclusion_basis": null},
            {"uk_inn": "3900000002", "uk_name": "ООО \"Старая УК\"", "start_date": "2015-05-01", "end_date": "2021-02-28", "excluded_date": "2021-02-28",
             "exclusion_basis": "Расторжение договора управления"},
            {"uk_inn": null, "uk_name": null, "start_date": null, "end_date": null, "excluded_date": null, "exclusion_basis": null}
        ],
        "stats": {"appeals_90d": 4, "applicants_90d": 3, "appeals_total": 17, "first_appeal": "2023-02-11",
                  "topics_90d": [{"topic": "Отопление", "n": 3}, {"topic": null, "n": 1}]},
        "active_prescriptions": [
            {"id": "ПР-2026-0412", "violation_type": "Отопление", "requirement": "Восстановить отопление в подъезде № 2",
             "issued_date": "2026-10-01", "deadline_date": "2026-12-07", "check_date": "2026-12-08", "status": "действует", "is_demo": true},
            {"id": "ПР-2026-0388", "violation_type": "Кровля", "requirement": "Устранить протечку", "issued_date": "2026-08-01",
             "deadline_date": "2026-10-01", "check_date": null, "status": "срок истёк, проверка не проведена", "is_demo": true}
        ]
    })
}

/// Сводка по дому, про который почти ничего не известно.
fn house_summary_bare_json() -> Value {
    json!({
        "id": 12001, "address": "пер. Тихий, д. 4", "territory": null, "year_built": null, "lat": null, "lon": null,
        "registry_address": null, "aliases": [], "uk": null, "uk_note": null, "management_history": [],
        "stats": {"appeals_90d": 0, "applicants_90d": 0, "appeals_total": 0, "first_appeal": null, "topics_90d": []},
        "active_prescriptions": []
    })
}

/// Лента дома: по записи каждого вида, у каждого вида свой набор ключей.
fn timeline_json() -> Value {
    json!([
        {"date": "2026-11-14", "kind": "действие", "appeal_id": 45062, "title": "Запрос в УК отправлен", "text": "О предоставлении информации"},
        {"date": "2026-11-02", "kind": "обращение", "appeal_id": 45990, "title": "Отопление", "text": "Холодные батареи", "open": true, "answer": null},
        {"date": "2026-10-01", "kind": "предписание", "title": "Предписание ПР-2026-0412: Отопление",
         "text": "Восстановить отопление в подъезде № 2. Срок до 07.12.2026, статус: действует", "demo": true},
        {"date": "2025-03-12", "kind": "обращение", "appeal_id": 30111, "title": null, "text": "Течёт крыша", "open": false,
         "answer": "Управляющей организации выдано предписание."},
        {"date": null, "kind": "дело", "title": "Дело об административном правонарушении, ч. 2 ст. 14.1.3",
         "text": "ООО \"Дом Плюс\"; повод: не исполнено предписание; итог: штраф, 125000 ₽"}
    ])
}

fn events_json() -> Value {
    json!([
        {"id": 301, "type": "uk_request_sent", "title": "Запрос в УК отправлен",
         "payload": {"body": "О предоставлении информации…", "to_email": "uk@example.ru", "to_name": "ООО \"Дом Плюс\"", "uk_inn": "3900000001"},
         "author": 11, "date": "2026-11-14", "due_date": "2026-11-19"},
        {"id": 302, "type": "priority_adjusted", "title": "Приоритет изменён вручную", "payload": {"delta": -20, "note": "дубль"},
         "author": null, "date": "2026-11-15", "due_date": null},
        {"id": 303, "type": "reopened", "title": "Обращение возвращено в работу", "payload": {}, "author": 1, "date": "2026-11-16", "due_date": null}
    ])
}

fn appeal_json() -> Value {
    json!({
        "id": 45062, "received": "2026-10-20", "source": "ПОС", "subject": "Многоквартирные дома", "topic": "Отопление",
        "address": "ул. Киевская, д. 103", "apartment": "12", "applicant": "Иванов Иван Иванович",
        "description": "Нет отопления в подъезде, телефоны УК не отвечают.", "answer": null, "is_open": true, "assignee": 11, "stage": "inspector",
        "problem": {"code": "no_heating", "label": "Нет отопления", "severity": 3, "norm_days": 1, "norm_text": "не более суток",
                    "norm_verified": true, "norm_source": "Постановление Правительства № 354", "apartment": true, "matched_by": "сохранено",
                    "matched_fragment": "", "determined_by": "модель", "about": "отсутствия отопления в подъезде"},
        "state": {"score": 120, "severity": 3, "severity_label": "авария или угроза жизни", "days_left": 2, "reply_due": "2026-11-19",
                  "inspect_due": "2026-10-25", "inspect_days_left": -23,
                  "reasons": [{"code": "severity", "text": "Нет отопления: авария или угроза жизни", "points": 60}],
                  "uk_status": "ответа нет, срок вышел", "citizen_status": "нет ответа", "uk_due": "2026-11-16", "knm_date": null, "chain": "нет"},
        "hints": [
            {"code": "house_knm_planned", "text": "По этому дому назначена проверка на 25.11 (обращение № 46567). Заявителю можно сообщить её дату.",
             "suggest": {"draft": "citizen_answer", "citizen_kind": "knm_planned"}},
            {"code": "prescription_same", "text": "По дому действует предписание по такому же нарушению, срок до 07.12.2026.",
             "suggest": {"draft": "citizen_answer", "citizen_kind": "prescription_active"}},
            {"code": "suggest_without_kind", "text": "Подсказка с письмом в УК", "suggest": {"draft": "uk_request"}},
            {"code": "others", "text": "За 90 дней на дом жаловались ещё 2 чел."}
        ],
        "events": events_json(),
        "house": house_summary_json(),
        "house_timeline": timeline_json(),
        "related_open": [
            {"id": 46567, "received": "2026-10-22", "problem": {"code": "roof_leak", "label": "Протечка кровли"}, "same_problem": false,
             "assignee": 1, "severity": 3, "days_left": 26, "uk_status": "ждём ответ", "uk_due": "2026-11-19",
             "citizen_status": "нет ответа", "knm_date": null}
        ],
        "next_step": {"code": "knm_planned", "title": "Назначить проверку", "why": "УК не ответила на запрос в срок (до 16.11)."}
    })
}

/// Старое закрытое обращение: без дома, состояния и исполнителя.
fn appeal_closed_json() -> Value {
    json!({
        "id": 17, "received": "2023-01-09", "source": "ПОС", "subject": null, "topic": null, "address": null, "apartment": null,
        "applicant": null, "description": "Не вывозят мусор.", "answer": "Вывоз мусора восстановлен.", "is_open": false, "assignee": null, "stage": "inspector",
        "problem": {"code": "topic", "label": "Иное", "severity": 1, "norm_days": null, "norm_text": "", "norm_verified": false,
                    "norm_source": "", "apartment": false, "matched_by": "тема", "matched_fragment": "", "determined_by": null, "about": null},
        "state": null, "hints": [], "events": [], "house": null, "house_timeline": [], "related_open": [], "next_step": null
    })
}

fn deadline_appeal_json() -> Value {
    json!({"date": "2026-11-19", "kind": "ответ УК", "appeal_id": 45062, "address": "ул. Киевская, д. 103", "assignee": 11,
           "title": "Нет отопления", "overdue": false, "days": 2})
}

fn deadline_prescription_json() -> Value {
    json!({"date": "2026-11-10", "kind": "срок предписания", "prescription_id": "ПР-2026-0388", "house_id": 8530,
           "address": null, "assignee": null, "title": null, "demo": true, "overdue": true, "days": -7})
}

// ---------- перечисления ----------

/// Значения каждого перечисления в JSON — ровно эти строки; `as_str`, `Display` и разбор из строки дают их же.
macro_rules! check_enum {
    ($name:ident, [$($value:literal),+ $(,)?]) => {{
        let expected: &[&str] = &[$($value),+];
        let actual: Vec<&str> = $name::ALL.iter().map(|v| v.as_str()).collect();
        assert_eq!(actual, expected, "значения {}", stringify!($name));
        for &v in $name::ALL {
            assert_eq!(serde_json::to_value(v).unwrap(), json!(v.as_str()));
            assert_eq!(serde_json::from_value::<$name>(json!(v.as_str())).unwrap(), v);
            assert_eq!(v.to_string(), v.as_str());
            assert_eq!(v.as_str().parse::<$name>().unwrap(), v);
        }
        assert!(serde_json::from_value::<$name>(json!("такого значения нет")).is_err());
        let err = "такого значения нет".parse::<$name>().unwrap_err();
        assert_eq!(err.what, stringify!($name));
        assert!(err.to_string().contains("такого значения нет"));
    }};
}

#[test]
fn enums_keep_wire_values() {
    check_enum!(UkStatus, ["нет запроса", "письмо направлено", "ждём ответ", "ответа нет, срок вышел", "устранено", "не устранено"]);
    check_enum!(CitizenStatus, ["нет ответа", "промежуточный ответ", "итоговый ответ"]);
    check_enum!(VisitKind, ["проверка предписания", "контрольное мероприятие"]);
    check_enum!(TimelineKind, ["обращение", "действие", "дело", "предписание"]);
    check_enum!(EventType, ["uk_request_sent", "uk_letter_sent", "uk_answered", "citizen_answered", "knm_planned",
                            "priority_adjusted", "problem_changed", "assigned", "closed", "reopened", "omsu_request_sent", "answer_received",
                            "handed_over", "knm_done", "prescription_issued", "prescription_checked"]);
    check_enum!(ChainStatus, ["нет", "нарушений нет", "нужно предписание", "предписание действует", "устранено", "не исполнено"]);
    check_enum!(InboxPhase, ["new", "waiting", "answered", "overdue"]);
    check_enum!(EvidenceKind, ["photo", "act", "none"]);
    check_enum!(InboxParty, ["uk", "omsu"]);
    check_enum!(DraftKind, ["uk_request", "info_letter", "citizen_answer"]);
    check_enum!(CitizenAnswerKind, ["uk_letter_sent", "knm_planned", "prescription_active", "knm_no_violation", "prescription_issued", "prescription_done", "prescription_not_done"]);
    check_enum!(BriefKind, ["state", "flag", "reason"]);
    check_enum!(NextStepCode, ["closed", "uk_answered", "knm_planned", "choose_uk", "citizen_answer", "uk_request", "knm_done", "prescription_issue", "prescription_check"]);
}

#[test]
fn russian_enums_have_labels() {
    assert_eq!(UkStatus::Overdue.label(), "ответа нет, срок вышел");
    assert_eq!(CitizenStatus::Final.label(), "итоговый ответ");
    assert_eq!(DeadlineKind::UkAnswer.label(), "ответ УК");
    assert_eq!(VisitKind::Knm.label(), "контрольное мероприятие");
    assert_eq!(TimelineKind::Case.label(), "дело");
    assert_eq!(format!("{}", UkStatus::Waiting), "ждём ответ");
}

#[test]
fn severity_is_a_number() {
    let severity: Severity = assert_roundtrip(json!(3));
    assert_eq!(severity, Severity::MAX);
    assert_eq!((severity.get(), severity.is_urgent(), severity.to_string().as_str()), (3, true, "3"));
    assert!(Severity(2).is_urgent() && !Severity(1).is_urgent());
    assert!(Severity(1) < Severity(2));
    assert_eq!(u8::from(Severity::from(2)), 2);
    assert!(serde_json::from_value::<Severity>(json!("3")).is_err());
}

// ---------- общие типы и справочники ----------

#[test]
fn common_types() {
    let reason: Reason = assert_roundtrip(json!({"code": "manual", "text": "Приоритет изменён инспектором", "points": -20}));
    assert_eq!(reason.points, -20);
    assert_roundtrip::<UkRef>(json!({"inn": "3900000001", "name": "ООО \"Дом Плюс\""}));
    assert_roundtrip::<ProblemRef>(json!({"code": "no_heating", "label": "Нет отопления"}));
    let counts: Counts = assert_roundtrip(counts_json());
    assert_eq!(counts.uk_waiting, 2);
    assert_roundtrip::<LatLon>(json!({"lat": 54.7195, "lon": 20.4985}));
    assert_roundtrip::<MonthCount>(json!({"month": "2026-11", "n": 0}));
    let error: ErrorBody = assert_roundtrip(json!({"detail": "Обращение не найдено"}));
    assert_eq!(error.detail, "Обращение не найдено");
}

#[test]
fn meta() {
    let meta: Meta = assert_roundtrip(json!({
        "today": "2026-11-17",
        "counts": counts_json(),
        "inspectors": [{"id": 1, "name": "Инспектор 1"}, {"id": 2, "name": "Инспектор 2"}],
        "severity_labels": {"3": "авария или угроза жизни", "2": "нет услуги", "1": "содержание дома", "0": "справочный вопрос"},
        "problem_types": [
            {"code": "gas", "label": "Запах или утечка газа", "severity": 3, "norm_days": 0, "norm_verified": true},
            {"code": "cleaning", "label": "Уборка", "severity": 1, "norm_days": null, "norm_verified": false}
        ],
        "event_types": {"uk_request_sent": "Запрос в УК отправлен", "reopened": "Обращение возвращено в работу"},
        "citizen_answer_kinds": {"uk_letter_sent": "В управляющую компанию направлено письмо", "knm_planned": "Назначено контрольное мероприятие",
                                 "prescription_active": "По дому действует предписание"},
        "map": {"yandex_key": "ключ-для-примера", "start": {"lat": 54.71, "lon": 20.51}}
    }));
    assert_eq!(meta.today, date(2026, 11, 17));
    assert_eq!(meta.severity_labels[&Severity(2)], "нет услуги");
    assert_eq!(meta.event_types[&EventType::Reopened], "Обращение возвращено в работу");
    assert_eq!(meta.citizen_answer_kinds.len(), 3); // в образце договора только три вида
    assert_eq!(meta.problem_types[1].norm_days, None);

    let map: MapSettings = assert_roundtrip(json!({"yandex_key": null, "start": {"lat": null, "lon": null}}));
    assert_eq!(map.start, MapStart { lat: None, lon: None });
}

// ---------- очередь ----------

#[test]
fn queue() {
    let item: QueueItem = assert_roundtrip(queue_item_json());
    assert_eq!(item.score, item.reasons.iter().map(|r| r.points).sum::<i32>());
    assert_eq!((item.uk_status, item.uk_due), (UkStatus::Waiting, Some(date(2026, 11, 19))));
    assert_eq!(item.brief.kind, BriefKind::State);
    assert_eq!(item.uk.as_ref().unwrap().inn, "3900000001");

    let bare: QueueItem = assert_roundtrip(queue_item_bare_json());
    assert_eq!((bare.house_id, bare.assignee, &bare.uk, bare.days_left), (None, None, &None, -3));
    assert_eq!((bare.citizen_status, bare.knm_date), (CitizenStatus::Interim, Some(date(2026, 11, 25))));

    assert_roundtrip::<Brief>(json!({"kind": "reason", "text": "До срока ответа заявителю 2 дня"}));

    let response: QueueResponse = assert_roundtrip(json!({"total": 468, "counts": counts_json(), "items": [queue_item_json(), queue_item_bare_json()]}));
    assert_eq!((response.total, response.items.len()), (468, 2));
    assert_roundtrip::<QueueResponse>(json!({"total": 0, "counts": counts_json(), "items": []}));

    let by_category: QueueResponse = assert_roundtrip(json!({
        "total": 2, "counts": counts_json(), "items": [],
        "categories": [{"code": "water", "label": "Водоснабжение и водоотведение", "count": 2}, {"code": "gas", "label": "Газоснабжение", "count": 0}]
    }));
    assert_eq!((by_category.categories.len(), by_category.categories[0].count), (2, 2));
    let filters: QueueFilters = assert_roundtrip(json!({"assignee": 11, "category": "water"}));
    assert_eq!(filters.category.as_deref(), Some("water"));
}

#[test]
fn old_answers_without_new_fields_are_rejected() {
    // обязательные поля второй версии: строка очереди без brief и счётчики без uk_waiting не разбираются
    let mut item = queue_item_json();
    item.as_object_mut().unwrap().remove("brief");
    assert!(serde_json::from_value::<QueueItem>(item).unwrap_err().to_string().contains("brief"));
    let mut counts = counts_json();
    counts.as_object_mut().unwrap().remove("uk_waiting");
    assert!(serde_json::from_value::<Counts>(counts).unwrap_err().to_string().contains("uk_waiting"));
    let mut appeal = appeal_json();
    appeal.as_object_mut().unwrap().remove("related_open");
    assert!(serde_json::from_value::<AppealDetail>(appeal).unwrap_err().to_string().contains("related_open"));
}

// ---------- обращение, действия, письма ----------

#[test]
fn appeal_detail() {
    let appeal: AppealDetail = assert_roundtrip(appeal_json());
    assert_eq!(appeal.problem.determined_by.as_deref(), Some("модель"));
    assert_eq!(appeal.state.as_ref().unwrap().uk_status, UkStatus::Overdue);
    assert_eq!(appeal.hints[0].suggest.as_ref().unwrap().citizen_kind, Some(CitizenAnswerKind::KnmPlanned));
    assert_eq!(appeal.hints[2].suggest.as_ref().unwrap().citizen_kind, None);
    assert_eq!(appeal.hints[3].suggest, None);
    assert_eq!(appeal.events[0].r#type, EventType::UkRequestSent);
    assert_eq!(appeal.events[0].payload["to_email"], "uk@example.ru");
    assert_eq!(appeal.events[1].payload["delta"], -20);
    assert_eq!(appeal.house.as_ref().unwrap().uk.as_ref().unwrap().rating_rank, Some(87));
    assert!(appeal.related_open[0].uk_status == UkStatus::Waiting && !appeal.related_open[0].same_problem);
    assert_eq!(appeal.next_step.as_ref().unwrap().code, NextStepCode::KnmPlanned);
    assert_eq!(appeal.personal_data_found, None);

    let closed: AppealDetail = assert_roundtrip(appeal_closed_json());
    assert!(closed.state.is_none() && closed.house.is_none() && closed.next_step.is_none() && closed.related_open.is_empty());

    // ответ на создание обращения: та же карточка и что найдено в тексте
    let mut created = appeal_json();
    created["personal_data_found"] = json!({"телефон": 1, "фио": 2});
    let created: AppealDetail = assert_roundtrip(created);
    assert_eq!(created.personal_data_found.unwrap()["фио"], 2);
}

#[test]
fn appeal_parts() {
    // примеры из договора
    let related: RelatedAppeal = assert_roundtrip(json!({
        "id": 46567, "received": "2026-10-22", "problem": {"code": "roof_leak", "label": "Протечка кровли"}, "same_problem": false,
        "assignee": 1, "severity": 3, "days_left": 26, "uk_status": "ждём ответ", "uk_due": "2026-11-19",
        "citizen_status": "нет ответа", "knm_date": null}));
    assert_eq!(related.severity, Severity(3));
    let step: NextStep = assert_roundtrip(json!({
        "code": "uk_request", "title": "Запросить управляющую компанию «УЮТ»",
        "why": "Письмо готово: без имени и телефона заявителя. Ответ — три рабочих дня."}));
    assert_eq!(step.code, NextStepCode::UkRequest);
    assert_roundtrip::<Hint>(json!({"code": "no_uk", "text": "Управляющая компания дома в справочнике не найдена: выберите её вручную."}));
    assert_roundtrip::<HintSuggest>(json!({"draft": "citizen_answer", "citizen_kind": "knm_planned"}));
    assert_roundtrip::<AppealState>(appeal_json()["state"].clone());
    assert_roundtrip::<AppealProblem>(appeal_closed_json()["problem"].clone());
}

#[test]
fn new_appeal_body() {
    let body: NewAppealBody = assert_roundtrip(json!({"text": "Уже две недели протекает крыша над кв. 32...", "address": "ул. Гайдара, д. 90"}));
    assert_eq!(body.address.as_deref(), Some("ул. Гайдара, д. 90"));
    assert_roundtrip::<NewAppealBody>(json!({
        "text": "Нет света в подъезде", "address": "ул. Ленина, д. 15", "house_id": 77, "municipality": "27701000",
        "applicant": "Петров Пётр Петрович", "topic": "Освещение", "source": "почта", "assignee": 4}));
    // пустые поля в тело не попадают
    let minimal = NewAppealBody { text: "Течёт кран".into(), ..Default::default() };
    assert_eq!(serde_json::to_value(&minimal).unwrap(), json!({"text": "Течёт кран"}));
}

#[test]
fn events() {
    for event in events_json().as_array().unwrap() {
        assert_roundtrip::<AppealEvent>(event.clone());
    }
    // пример из договора
    let body: NewEventBody = assert_roundtrip(json!({
        "type": "uk_request_sent", "payload": {"body": "текст письма", "to_email": "uk@example.ru"}, "author": 1}));
    assert_eq!((body.r#type, body.author), (EventType::UkRequestSent, Some(1)));
    assert_roundtrip::<NewEventBody>(json!({"type": "knm_planned", "payload": {"date": "2026-11-25"}}));
    // без payload — пустой объект, как у сервера
    let reopened: NewEventBody = serde_json::from_value(json!({"type": "reopened"})).unwrap();
    assert_eq!(reopened.payload, json!({}));
    assert_eq!(serde_json::to_value(&reopened).unwrap(), json!({"type": "reopened", "payload": {}}));
    assert!(serde_json::from_value::<NewEventBody>(json!({"type": "придумано"})).is_err());
}

#[test]
fn drafts() {
    assert_roundtrip::<DraftBody>(json!({"kind": "uk_request"}));
    let body: DraftBody = assert_roundtrip(json!({"kind": "citizen_answer", "citizen_kind": "knm_planned"}));
    assert_eq!(body.citizen_kind, Some(CitizenAnswerKind::KnmPlanned));
    assert_roundtrip::<DraftBody>(json!({"kind": "info_letter", "uk_inn": "3900000001"}));
    // как у сервера: без kind — запрос в УК
    assert_eq!(serde_json::from_value::<DraftBody>(json!({})).unwrap(), DraftBody::default());
    assert_eq!(DraftBody::default().kind, DraftKind::UkRequest);

    let request: Draft = assert_roundtrip(json!({
        "kind": "uk_request", "to_name": "ООО \"Дом Плюс\"", "to_email": "uk@example.ru", "to_inn": "3900000001",
        "subject": "О предоставлении информации", "body": "О предоставлении информации\n\nВ Министерство поступило обращение…",
        "due_date": "2026-11-20", "apartment_included": true, "check": []}));
    let Draft::Letter(letter) = &request else { panic!("ждали письмо в УК") };
    assert_eq!((letter.kind, letter.due_date, letter.to_inn.as_deref()), (DraftKind::UkRequest, Some(date(2026, 11, 20)), Some("3900000001")));
    assert!(request.body().starts_with("О предоставлении"));

    // УК неизвестна: пустые строки и to_inn = null; проверка нашла лишнее
    let info: Draft = assert_roundtrip(json!({
        "kind": "info_letter", "to_name": "", "to_email": "", "to_inn": null, "subject": "О соблюдении обязательных требований",
        "body": "О соблюдении обязательных требований…", "due_date": null, "apartment_included": false, "check": ["телефон", "ФИО с инициалами"]}));
    let Draft::Letter(letter) = &info else { panic!("ждали письмо в УК") };
    assert_eq!((letter.due_date, letter.to_inn.as_deref(), letter.check.len()), (None, None, 2));

    // ответ заявителю: kind — вид ответа, а не «citizen_answer»; получатель — заявитель, поэтому to_inn = null
    let answer: Draft = assert_roundtrip(json!({
        "kind": "knm_planned", "title": "Назначено контрольное мероприятие",
        "body": "Министерство, рассмотрев Ваше обращение, сообщает следующее.", "to_inn": null}));
    let Draft::CitizenAnswer(citizen) = &answer else { panic!("ждали ответ заявителю") };
    assert_eq!((citizen.kind, citizen.to_inn.as_deref()), (CitizenAnswerKind::KnmPlanned, None));
    assert!(serde_json::from_value::<Draft>(json!({"kind": "citizen_answer", "title": "", "body": "", "to_inn": null})).is_err());
    assert!(answer.body().starts_with("Министерство"));
}

// ---------- дом ----------

#[test]
fn house() {
    let summary: HouseSummary = assert_roundtrip(house_summary_json());
    assert_eq!(summary.management_history[1].end_date, Some(date(2021, 2, 28)));
    assert_eq!(summary.stats.topics_90d[1].topic, None);
    assert_eq!(summary.active_prescriptions[1].check_date, None);
    let bare: HouseSummary = assert_roundtrip(house_summary_bare_json());
    assert!(bare.uk.is_none() && bare.lat.is_none() && bare.stats.first_appeal.is_none());

    // карточка дома: поля сводки лежат на том же уровне, что и остальные
    let mut card = house_summary_json();
    card["monthly"] = json!([{"month": "2026-10", "n": 3}, {"month": "2026-11", "n": 0}]);
    card["open_appeals"] = json!([queue_item_json()]);
    card["timeline"] = timeline_json();
    card["timeline_total"] = json!(17);
    let detail: HouseDetail = assert_roundtrip(card);
    assert_eq!((detail.summary.id, detail.timeline_total, detail.open_appeals[0].id), (8530, 17, 45062));
    assert_eq!(detail.address, "ул. Киевская, д. 101-105"); // через Deref к сводке

    let mut card = house_summary_bare_json();
    card.as_object_mut().unwrap().extend(json!({"monthly": [], "open_appeals": [], "timeline": [], "timeline_total": 0}).as_object().unwrap().clone());
    assert_roundtrip::<HouseDetail>(card);

    assert_roundtrip::<HouseUk>(house_summary_json()["uk"].clone());
    assert_roundtrip::<HouseStats>(house_summary_json()["stats"].clone());
    assert_roundtrip::<TopicCount>(json!({"topic": "Отопление", "n": 3}));
    assert_roundtrip::<ManagementRecord>(house_summary_json()["management_history"][1].clone());
    assert_roundtrip::<Prescription>(house_summary_json()["active_prescriptions"][0].clone());
}

#[test]
fn timeline_keeps_each_kind_keys() {
    let items: Vec<TimelineItem> = assert_roundtrip(timeline_json());
    let kinds: Vec<TimelineKind> = items.iter().map(|i| i.kind).collect();
    assert_eq!(kinds, [TimelineKind::Action, TimelineKind::Appeal, TimelineKind::Prescription, TimelineKind::Appeal, TimelineKind::Case]);
    // у обращения без ответа ключ answer есть и равен null; у остальных записей ключа нет
    assert_eq!((items[1].answer.clone(), items[1].answer_text(), items[1].open), (Some(None), None, Some(true)));
    assert_eq!(items[3].answer_text(), Some("Управляющей организации выдано предписание."));
    assert_eq!((items[0].answer.clone(), items[0].open, items[0].demo, items[0].appeal_id), (None, None, None, Some(45062)));
    assert_eq!((items[2].demo, items[2].appeal_id), (Some(true), None));
    assert_eq!((items[4].date, items[4].appeal_id), (None, None));
    let written = serde_json::to_value(&items).unwrap();
    assert!(written[1].as_object().unwrap().contains_key("answer") && written[1]["answer"].is_null());
    assert!(!written[0].as_object().unwrap().contains_key("answer"));
}

#[test]
fn house_search_and_hot_houses() {
    let found: Vec<HouseSearchItem> = assert_roundtrip(json!([
        {"id": 8530, "address": "ул. Киевская, д. 101-105", "territory": "Городской округ \"Город Калининград\"", "municipality": "27701000",
         "uk_name": "ООО \"Дом Плюс\""},
        {"id": 12001, "address": "пер. Тихий, д. 4", "territory": null, "municipality": "27701000", "uk_name": null}
    ]));
    assert_eq!(found[1].uk_name, None);
    assert_roundtrip::<Vec<HouseSearchItem>>(json!([]));

    // примеры из договора
    let hot: HotHouse = assert_roundtrip(json!({
        "house_id": 3863, "address": "ул. Старшины Дадаева, д. 71", "uk_name": "ООО \"УК \"Мой Дом-1\"",
        "appeals_90d": 11, "applicants_90d": 8, "open": 1}));
    assert_eq!((hot.appeals_90d, hot.applicants_90d, hot.open), (11, 8, 1));
    let rows: Vec<HotHouseRow> = assert_roundtrip(json!([
        {"house_id": 3863, "address": "ул. Старшины Дадаева, д. 71", "uk_name": "ООО \"УК \"Мой Дом-1\"", "appeals_90d": 11, "applicants_90d": 8,
         "open": 1, "territory": "Городской округ \"Город Калининград\"", "uk_inn": "3900000003", "last_received": "2026-11-15"},
        {"house_id": 12001, "address": "пер. Тихий, д. 4", "uk_name": null, "appeals_90d": 5, "applicants_90d": 4, "open": 0,
         "territory": null, "uk_inn": null, "last_received": "2026-10-30"}
    ]));
    assert_eq!(rows[0].last_received, date(2026, 11, 15));
}

// ---------- компания ----------

#[test]
fn company() {
    let found: Vec<CompanyBrief> = assert_roundtrip(json!([
        {"inn": "3900000001", "name": "ООО \"Дом Плюс\"", "email": "uk@example.ru", "territory": "Городской округ \"Город Калининград\"",
         "houses_count": 112, "rating_score": 41},
        {"inn": "3900000009", "name": "ТСЖ \"Тихое\"", "email": null, "territory": null, "houses_count": null, "rating_score": null}
    ]));
    assert_eq!(found[1].houses_count, None);

    let detail: CompanyDetail = assert_roundtrip(json!({
        "inn": "3900000001", "name": "ООО \"Дом Плюс\"", "name_full": "Общество с ограниченной ответственностью \"Дом Плюс\"",
        "type": "Управляющая организация", "territory": "Городской округ \"Город Калининград\"", "legal_address": "г. Калининград, ул. Примерная, д. 1",
        "phone": "+7 4012 00-00-00", "email": "uk@example.ru", "site": "https://example.ru", "houses_count": 112,
        "rating": {"score": 41, "rank": 87, "of": 120, "source": "мониторинг Народного фронта и министерства, 30.06.2026"},
        "stats": {"houses_with_appeals": 64, "appeals_365d": 310, "appeals_90d": 95, "open_now": 22},
        "cases": {"n": 15, "fines": 225000, "paid": 62500.5, "not_fulfilled": 4},
        "prescriptions": [{"status": "действует", "n": 7}, {"status": "исполнено", "n": 3}],
        "top_houses": [{"id": 8530, "address": "ул. Киевская, д. 101-105", "n": 17, "applicants": 9}],
        "monthly": [{"month": "2026-10", "n": 30}, {"month": "2026-11", "n": 12}]
    }));
    assert_eq!(detail.r#type.as_deref(), Some("Управляющая организация"));
    assert_eq!((detail.cases.fines, detail.cases.paid), (225000.0, 62500.5));
    assert_eq!(detail.rating.as_ref().unwrap().of, 120);

    let unknown: CompanyDetail = assert_roundtrip(json!({
        "inn": "3900000009", "name": "ТСЖ \"Тихое\"", "name_full": null, "type": null, "territory": null, "legal_address": null,
        "phone": null, "email": null, "site": null, "houses_count": null, "rating": null,
        "stats": {"houses_with_appeals": 0, "appeals_365d": 0, "appeals_90d": 0, "open_now": 0},
        "cases": {"n": 0, "fines": 0, "paid": 0, "not_fulfilled": 0},
        "prescriptions": [], "top_houses": [], "monthly": []
    }));
    assert!(unknown.rating.is_none());
    // целая сумма пишется без дробной части, как у прежнего сервера
    assert_eq!(serde_json::to_string(&unknown.cases).unwrap(), r#"{"n":0,"fines":0,"paid":0,"not_fulfilled":0}"#);
    assert_roundtrip::<CompanyRating>(json!({"score": 80, "rank": null, "of": 120, "source": "рейтинг"}));
    assert_roundtrip::<CompanyStats>(json!({"houses_with_appeals": 1, "appeals_365d": 2, "appeals_90d": 1, "open_now": 0}));
    assert_roundtrip::<CompanyCases>(json!({"n": 2, "fines": 25000, "paid": 12500, "not_fulfilled": 0}));
    assert_roundtrip::<PrescriptionStatusCount>(json!({"status": "не исполнено", "n": 4}));
    assert_roundtrip::<CompanyTopHouse>(json!({"id": 1, "address": "ул. Ленина, д. 15", "n": 3, "applicants": 2}));
}

// ---------- сроки и выезды ----------

#[test]
fn deadlines() {
    let by_appeal: DeadlineItem = assert_roundtrip(deadline_appeal_json());
    assert_eq!((by_appeal.kind, by_appeal.appeal_id, by_appeal.demo), (DeadlineKind::UkAnswer, Some(45062), None));
    // срок инспектора: новый вид, у него тоже номер обращения, а полей предписания нет
    let inspect: DeadlineItem = assert_roundtrip(json!({
        "date": "2026-11-22", "kind": "организовать проверку", "appeal_id": 45063, "address": "ул. Ленина, д. 15", "assignee": 11,
        "title": "Уборка подъезда", "overdue": false, "days": 5}));
    assert_eq!((inspect.kind, inspect.appeal_id, inspect.prescription_id), (DeadlineKind::OrganizeInspection, Some(45063), None));
    assert_eq!(DeadlineKind::OrganizeInspection.label(), "организовать проверку");
    let by_prescription: DeadlineItem = assert_roundtrip(deadline_prescription_json());
    assert_eq!((by_prescription.prescription_id.as_deref(), by_prescription.house_id, by_prescription.days), (Some("ПР-2026-0388"), Some(8530), -7));

    let response: DeadlinesResponse = assert_roundtrip(json!({
        "today": "2026-11-17", "until": "2026-12-01", "total": 2, "overdue": 1, "items": [deadline_prescription_json(), deadline_appeal_json()]}));
    assert_eq!((response.until, response.overdue), (date(2026, 12, 1), 1));
    assert_roundtrip::<DeadlinesResponse>(json!({"today": "2026-11-17", "until": "2026-11-17", "total": 0, "overdue": 0, "items": []}));
}

#[test]
fn visits() {
    let check: VisitPoint = assert_roundtrip(json!({
        "kind": "проверка предписания", "title": "Отопление", "prescription_id": "ПР-2026-0412", "house_id": 8530,
        "address": "ул. Киевская, д. 101-105", "lat": 54.6712, "lon": 20.5031, "demo": true, "inspector": 8,
        "priority": 2, "priority_reason": "проверка предписания просрочена"}));
    assert_eq!((check.kind, check.appeal_id, check.demo), (VisitKind::PrescriptionCheck, None, Some(true)));
    let knm: VisitPoint = assert_roundtrip(json!({
        "kind": "контрольное мероприятие", "title": null, "appeal_id": 46567, "house_id": 12001, "address": null,
        "lat": null, "lon": null, "inspector": null, "priority": 3}));
    assert_eq!((knm.kind, knm.prescription_id.as_deref(), knm.demo), (VisitKind::Knm, None, None));

    let without_house: VisitPoint = assert_roundtrip(json!({
        "kind": "контрольное мероприятие", "title": null, "appeal_id": 42, "house_id": null,
        "address": "Адрес из обращения", "lat": null, "lon": null, "inspector": 1, "priority": 3}));
    assert_eq!(without_house.house_id, None);

    let ordered: VisitsResponse = assert_roundtrip(json!({
        "day": "2026-11-19", "ordered": true, "km_straight": 19.4,
        "points": [serde_json::to_value(&check).unwrap(), serde_json::to_value(&knm).unwrap()],
        "start": {"lat": 54.7195, "lon": 20.4985},
        "note": "Без координат: 1. Эти адреса стоят в конце списка и в маршрут не входят.", "start_default": true, "round_trip": true}));
    assert_eq!((ordered.km_straight, ordered.start_default), (Some(19.4), true));
    let empty: VisitsResponse = assert_roundtrip(json!({
        "day": "2026-11-20", "ordered": false, "km_straight": null, "points": [], "start": null, "note": null, "start_default": false, "round_trip": false}));
    assert!(empty.start.is_none() && !empty.ordered);
    assert_eq!(check.priority, 2);
    // прежний ответ без новых полей тоже разбирается: обычная очередь, маршрут с возвратом
    let old: VisitPoint = serde_json::from_value(json!({"kind": "контрольное мероприятие", "title": null, "house_id": 1,
        "address": null, "lat": null, "lon": null, "inspector": null})).unwrap();
    assert_eq!((old.priority, old.priority_reason), (3, None));
    assert_roundtrip::<Place>(json!({"label": "Калининград, Ленинский проспект, 1", "lat": 54.7104, "lon": 20.5101}));
}

// ---------- нагрузка ----------

#[test]
fn load() {
    let response: LoadResponse = assert_roundtrip(json!({
        "today": "2026-11-17", "average_open": 23.4,
        "inspectors": [
            {"id": 1, "name": "Инспектор 1", "open": 21, "urgent": 8, "reply_soon": 7, "visits_7d": 7, "overloaded": false, "knm": 2,
             "districts": ["Калининград"], "prescriptions": 4, "knm_7d": 1, "issued_7d": 2, "knm_done_7d": 3, "knm_violations_7d": 2},
            {"id": 16, "name": "Инспектор 16", "open": 41, "urgent": 12, "reply_soon": 9, "visits_7d": 0, "overloaded": true, "knm": 0,
             "districts": ["Зеленоградский", "Пионерский"], "prescriptions": 0, "knm_7d": 0, "issued_7d": 0, "knm_done_7d": 0, "knm_violations_7d": 0}
        ]}));
    assert_eq!((response.average_open, response.inspectors[0].knm, response.inspectors[1].overloaded), (23.4, 2, true));

    // примеры из договора
    let suggestion: LoadSuggestion = assert_roundtrip(json!({
        "average_open": 23.4, "limit": 27, "total": 31, "from": [16, 4, 3, 18, 13], "after": {"min": 20, "max": 27},
        "moves": [{"appeal_id": 46001, "from": 16, "to": 14, "address": "ул. Гайдара, д. 90", "problem_label": "Уборка", "severity": 1, "days_left": 21}]}));
    assert_eq!((suggestion.limit, suggestion.from.len(), suggestion.after.max, suggestion.moves[0].to), (27, 5, 27, 14));
    assert_roundtrip::<SuggestedMove>(json!({
        "appeal_id": 46002, "from": 4, "to": 2, "address": null, "problem_label": "Иное", "severity": 0, "days_left": 30}));
    assert_roundtrip::<LoadSuggestion>(json!({"average_open": 20.0, "limit": 23, "total": 0, "from": [], "after": {"min": 18, "max": 22}, "moves": []}));

    let body: LoadApplyBody = assert_roundtrip(json!({"moves": [{"appeal_id": 46001, "to": 14}], "author": 1}));
    assert_eq!((body.moves[0].appeal_id, body.moves[0].to, body.author), (46001, 14, Some(1)));
    assert_roundtrip::<LoadApplyBody>(json!({"moves": []}));
    let done: LoadApplyResponse = assert_roundtrip(json!({"moved": 31}));
    assert_eq!(done.moved, 31);
}

// ---------- обзор дня, поиск, загрузка файла, смена «сегодня» ----------

#[test]
fn overview() {
    // пример из договора: вместо /* ... */ подставлены строка очереди и срок
    let overview: Overview = assert_roundtrip(json!({
        "today": "2026-11-17",
        "counts": {"mine": {"open": 21, "urgent": 8, "reply_soon": 7, "reply_overdue": 0, "uk_overdue": 0, "uk_waiting": 0},
                   "all": {"open": 468, "urgent": 118, "reply_soon": 88, "reply_overdue": 15, "uk_overdue": 0, "uk_waiting": 0}},
        "nearest_reply_due": "2026-11-18",
        "take_now": [queue_item_json(), queue_item_bare_json()],
        "day": {"visits": 6, "visits_km": 19.4, "deadlines_overdue": 0, "deadlines_today": 6, "deadlines_tomorrow": 1,
                "next_deadline": deadline_appeal_json()},
        "incoming": {"from": "2026-10-19", "to": "2026-11-17", "total": 599, "total_before": 377,
                     "days": [{"day": "2026-10-19", "n": 59, "before": 10}, {"day": "2026-10-20", "n": 0, "before": 0}]},
        "hot_houses": [{"house_id": 3863, "address": "ул. Старшины Дадаева, д. 71", "uk_name": "ООО \"УК \"Мой Дом-1\"",
                        "appeals_90d": 11, "applicants_90d": 8, "open": 1}]
    }));
    assert_eq!((overview.counts.mine.open, overview.counts.all.open), (21, 468));
    assert_eq!(overview.nearest_reply_due, Some(date(2026, 11, 18)));
    assert_eq!(overview.day.next_deadline.as_ref().unwrap().kind, DeadlineKind::UkAnswer);
    assert_eq!((overview.incoming.total, overview.incoming.days[0].before), (599, 10));

    // специалист без обращений, выездов и сроков
    let quiet: Overview = assert_roundtrip(json!({
        "today": "2026-11-17", "counts": {"mine": counts_json(), "all": counts_json()}, "nearest_reply_due": null, "take_now": [],
        "day": {"visits": 0, "visits_km": null, "deadlines_overdue": 0, "deadlines_today": 0, "deadlines_tomorrow": 0, "next_deadline": null},
        "incoming": {"from": "2026-10-19", "to": "2026-11-17", "total": 0, "total_before": 0, "days": []},
        "hot_houses": []
    }));
    assert!(quiet.day.next_deadline.is_none() && quiet.day.visits_km.is_none());
    assert_roundtrip::<IncomingDay>(json!({"day": "2026-11-17", "n": 12, "before": 7}));
}

#[test]
fn search() {
    let found: SearchResponse = assert_roundtrip(json!({
        "appeals": [{"id": 45062, "address": "ул. Киевская, д. 103", "problem_label": "Нет отопления", "is_open": true, "received": "2026-10-20"},
                    {"id": 450, "address": null, "problem_label": "Иное", "is_open": false, "received": "2023-03-01"}],
        "houses": [{"id": 8530, "address": "ул. Киевская, д. 101-105", "territory": null, "municipality": "27701000", "uk_name": null}],
        "companies": [{"inn": "3900000001", "name": "ООО \"Дом Плюс\"", "email": null, "territory": null, "houses_count": 112, "rating_score": 41}]
    }));
    assert_eq!((found.appeals.len(), found.houses.len(), found.companies.len()), (2, 1, 1));
    assert!(!found.appeals[1].is_open);
    let nothing: SearchResponse = assert_roundtrip(json!({"appeals": [], "houses": [], "companies": []}));
    assert_eq!(nothing, SearchResponse::default());
}

#[test]
fn import_response() {
    let done: ImportResponse = assert_roundtrip(json!({
        "rows": 12, "added": 10, "opened": 9, "history": 1, "duplicates": 2, "no_text": 0, "no_house": 1, "top": [queue_item_json()]}));
    assert_eq!((done.rows, done.added, done.opened, done.history, done.duplicates, done.no_text, done.no_house), (12, 10, 9, 1, 2, 0, 1));
    assert_roundtrip::<ImportResponse>(json!({"rows": 0, "added": 0, "opened": 0, "history": 0, "duplicates": 0, "no_text": 0, "no_house": 0, "top": []}));
}

// ---------- параметры запросов ----------

/// Строка запроса, как её читает axum, и обратно; пары из `query_pairs` дают ту же строку.
fn check_query<T>(query: &T, expected: &str)
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    assert_eq!(serde_urlencoded::from_str::<T>(expected).as_ref(), Ok(query), "разбор «{expected}»");
    let mut written: Vec<(String, String)> = serde_urlencoded::from_str(&serde_urlencoded::to_string(query).unwrap()).unwrap();
    let mut wanted: Vec<(String, String)> = serde_urlencoded::from_str(expected).unwrap();
    let mut pairs = query_pairs(query);
    written.sort();
    wanted.sort();
    pairs.sort();
    assert_eq!(written, wanted, "запись в строку запроса");
    assert_eq!(pairs, wanted, "query_pairs");
}

#[test]
fn queue_filters_as_query() {
    check_query(&QueueFilters::default(), "");
    check_query(
        &QueueFilters { assignee: Some(11), limit: Some(50), offset: Some(0), ..Default::default() },
        "assignee=11&limit=50&offset=0",
    );
    check_query(
        &QueueFilters {
            territory: Some("Городской округ \"Город Калининград\"".into()),
            severity: Some(Severity(3)),
            uk_status: Some(UkStatus::Overdue),
            citizen_status: Some(CitizenStatus::NoAnswer),
            ..Default::default()
        },
        "territory=%D0%93%D0%BE%D1%80%D0%BE%D0%B4%D1%81%D0%BA%D0%BE%D0%B9+%D0%BE%D0%BA%D1%80%D1%83%D0%B3+%22%D0%93%D0%BE%D1%80%D0%BE%D0%B4+%D0%9A%D0%B0%D0%BB%D0%B8%D0%BD%D0%B8%D0%BD%D0%B3%D1%80%D0%B0%D0%B4%22\
         &severity=3&uk_status=%D0%BE%D1%82%D0%B2%D0%B5%D1%82%D0%B0+%D0%BD%D0%B5%D1%82%2C+%D1%81%D1%80%D0%BE%D0%BA+%D0%B2%D1%8B%D1%88%D0%B5%D0%BB\
         &citizen_status=%D0%BD%D0%B5%D1%82+%D0%BE%D1%82%D0%B2%D0%B5%D1%82%D0%B0",
    );
    // фильтры второй версии: в запрос попадают только включённые
    check_query(&QueueFilters { urgent: true, soon: true, uk_waiting: true, ..Default::default() }, "urgent=true&soon=true&uk_waiting=true");
    assert_eq!(query_pairs(&QueueFilters { soon: true, ..Default::default() }), [("soon".to_string(), "true".to_string())]);
    let off: QueueFilters = serde_urlencoded::from_str("urgent=false&assignee=1").unwrap();
    assert_eq!(off, QueueFilters { assignee: Some(1), ..Default::default() });
    assert!(serde_urlencoded::from_str::<QueueFilters>("uk_status=%D0%BD%D0%B5%D1%82").is_err());
}

#[test]
fn other_queries() {
    check_query(&HouseSearchQuery::default(), "");
    check_query(&HouseSearchQuery { search: "киевская 103".into(), limit: Some(15) }, "search=%D0%BA%D0%B8%D0%B5%D0%B2%D1%81%D0%BA%D0%B0%D1%8F+103&limit=15");
    check_query(&CompanySearchQuery { search: "3906".into(), limit: None }, "search=3906");
    check_query(&HotHousesQuery { limit: Some(30) }, "limit=30");
    check_query(&HotHousesQuery::default(), "");
    check_query(&DeadlinesQuery { days: Some(14), assignee: Some(8), limit: None, ..Default::default() }, "days=14&assignee=8");
    check_query(&DeadlinesQuery::default(), "");
    check_query(
        &VisitsQuery { day: Some(date(2026, 11, 19)), inspector: Some(8), start_lat: Some(54.71), start_lon: Some(20.51), round_trip: None },
        "day=2026-11-19&inspector=8&start_lat=54.71&start_lon=20.51",
    );
    check_query(&VisitsQuery::default(), "");
    check_query(&OverviewQuery { assignee: 1 }, "assignee=1");
    assert!(serde_urlencoded::from_str::<OverviewQuery>("").is_err());
    check_query(&SearchQuery { q: "киевская 103".into() }, "q=%D0%BA%D0%B8%D0%B5%D0%B2%D1%81%D0%BA%D0%B0%D1%8F+103");
    check_query(&SearchQuery::default(), "");
    check_query(&ImportQuery { filename: "new.csv".into() }, "filename=new.csv");
}

#[test]
fn management_districts() {
    let answer: DistrictsResponse = assert_roundtrip(json!({
        "today": "2026-11-17", "unknown_year": 199,
        "districts": [{"code": "27510", "name": "Зеленоградский", "full_name": "Зеленоградский муниципальный округ",
            "population": 39621, "year": 1558, "open": 13, "urgent": 1, "total": 3541,
            "inspectors": [{"id": 3, "open": 2}, {"id": 8, "open": 2}], "assigned": [3, 8]}]}));
    assert_eq!(answer.districts[0].inspectors[1], DistrictInspector { id: 8, open: 2 });
    assert_eq!(answer.districts[0].assigned, [3, 8]);
    assert!(serde_json::from_value::<DistrictsResponse>(json!({"today": "2026-11-17", "districts": []})).is_err());
}

#[test]
fn unknown_deadline_kind_does_not_break_response() {
    let expected = ["ответ заявителю", "ответ УК", "организовать проверку", "контрольное мероприятие", "срок предписания", "проверка предписания"];
    assert_eq!(DeadlineKind::ALL.iter().map(|kind| kind.as_str()).collect::<Vec<_>>(), expected);
    for &kind in DeadlineKind::ALL {
        assert_eq!(serde_json::to_value(kind).unwrap(), json!(kind.as_str()));
        assert_eq!(serde_json::from_value::<DeadlineKind>(json!(kind.as_str())).unwrap(), kind);
        assert_eq!(kind.to_string(), kind.as_str());
        assert_eq!(kind.as_str().parse::<DeadlineKind>().unwrap(), kind);
    }
    assert!("такого значения нет".parse::<DeadlineKind>().is_err());
    let kind: DeadlineKind = serde_json::from_str("\"новый вид срока\"").unwrap();
    assert_eq!(kind, DeadlineKind::Unknown);
}

#[test]
fn management_cabinet() {
    let summary: DepartmentSummary = assert_roundtrip(json!({
        "today": "2026-11-17", "week_end": "2026-11-24", "in_work": 468, "waiting_uk": 40, "citizen_overdue": 12, "knm_week": 5, "prescriptions_week": 9}));
    assert_eq!(summary.in_work, 468);
    let map: DepartmentMap = assert_roundtrip(json!({
        "points": [{"appeal_id": 7, "severity": 3, "lat": 54.7, "lon": 20.5, "label": "Нет отопления",
            "address": "ул. Киевская, д. 103", "days_left": -2, "inspector": 4}, {"appeal_id": 8, "severity": 0, "lat": 54.8, "lon": 20.4,
            "label": "Иное", "days_left": 5}],
        "without_coordinates": 3}));
    assert_eq!(map.points[1].inspector, None);
    let detail: InspectorDetail = assert_roundtrip(json!({
        "appeals": [{"id": 7, "problem": "Нет отопления", "address": null, "severity": 3, "days_left": 2}], "appeals_total": 20,
        "prescriptions": [{"id": "ДЕМО-0001", "number": "ДЕМО-ЖК/2026-0001", "house_id": 5, "address": "ул. Земельная, д. 4А",
            "violation": "Отопление", "deadline": "2026-11-10", "check_date": "2026-11-17", "status": "действует", "demo": true}],
        "knm": [{"appeal_id": 7, "date": "2026-11-20", "address": null, "problem": "Нет отопления"}],
        "issued_week": [{"id": "ПР-9-1", "number": "ПР-9-1", "house_id": 5, "address": "ул. Земельная, д. 4А", "violation": "Отопление",
            "deadline": "2026-11-24", "check_date": "2026-11-24", "status": "действует", "demo": false, "appeal_id": 9, "issued": "2026-11-15"}],
        "knm_results_week": [{"appeal_id": 9, "date": "2026-11-15", "violation": true, "address": null, "problem": "Нет отопления"}]}));
    assert_eq!(detail.knm[0].date, date(2026, 11, 20));
    assert_eq!(detail.issued_week[0].appeal_id, Some(9));
    assert!(detail.knm_results_week[0].violation);
}

#[test]
fn inbox() {
    let response: InboxResponse = assert_roundtrip(json!({
        "today": "2026-11-17",
        "districts": [{"code": "27507", "name": "Гурьевский", "count": 15}, {"code": "none", "name": "Округ не определён", "count": 1}],
        "counts": {"new": 184, "waiting": 6, "answered": 5, "overdue": 4},
        "items": [{
            "id": 45617, "phase": "answered", "received": "2026-10-20", "reply_due": "2026-11-19", "days_left": 2, "severity": 1,
            "problem": "Места общего пользования", "text": "Не убирают подъезд", "address": "ул. Киевская, д. 103",
            "district": "27507", "district_name": "Гурьевский", "uk": {"inn": "3900000001", "name": "ООО \"Дом\""},
            "uk_request": {"sent": "2026-11-13", "due": "2026-11-18"}, "omsu_request": null, "wait_due": null, "wait_days": null,
            "answer": {"date": "2026-11-16", "from": "omsu", "evidence": "act", "note": ""}}]}));
    assert_eq!(response.items[0].phase, InboxPhase::Answered);
    assert_eq!(response.items[0].answer.as_ref().map(|a| (a.from, a.evidence)), Some((InboxParty::Omsu, EvidenceKind::Act)));
    let options: HandoverOptions = assert_roundtrip(json!({
        "district_name": "Гурьевский", "inspectors": [{"id": 18, "name": "Инспектор 18", "open": 11}], "default": 18, "fallback": false}));
    assert_eq!(options.default, Some(18));
    // тело передачи без номера инспектора означает «наименее загруженный»
    let body: InboxHandoverBody = serde_json::from_value(json!({})).unwrap();
    assert_eq!((body.inspector, body.note.as_str()), (None, ""));
}
