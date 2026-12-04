//! Черновики писем: запрос в управляющую компанию, информационное письмо и ответ заявителю.
//! Черновик ничего не сохраняет: отправку фиксирует действие инспектора.

use axum::Json;
use axum::extract::{Path, State};
use inspector_domain::letters::{self, BatchItem, CitizenKind, Letter, LetterKind, Uk};
use inspector_dto::{AppealDetail, BatchDraftBody, CitizenAnswerDraft, CitizenAnswerKind, Draft, DraftKind, EventType, LetterDraft};

use crate::app::AppState;
use crate::appeal::{appeal_detail, earliest_knm};
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::params::{Body, path_int};
use crate::recompute::iso_date;

/// Что пришло в теле: виды письма остаются строками, пока не найдено обращение, — у неизвестного вида код 400,
/// но обращения с таким номером может и не быть, а это 404.
struct Request {
    kind: String,
    citizen_kind: Option<String>,
    uk_inn: Option<String>,
}

fn parse_body(body: &Body) -> ApiResult<Request> {
    Ok(Request {
        kind: body
            .text_or_default("kind")?
            .unwrap_or_else(|| DraftKind::default().as_str().to_string()),
        citizen_kind: body.text_opt("citizen_kind")?.filter(|k| !k.is_empty()),
        uk_inn: body.text_opt("uk_inn")?.filter(|inn| !inn.is_empty()),
    })
}

fn letter_draft(letter: Letter, to_inn: Option<String>) -> Draft {
    Draft::Letter(LetterDraft {
        kind: match letter.kind {
            LetterKind::UkRequest => DraftKind::UkRequest,
            LetterKind::InfoLetter => DraftKind::InfoLetter,
        },
        to_name: letter.to_name,
        to_email: letter.to_email,
        subject: letter.subject,
        body: letter.body,
        due_date: letter.due_date,
        apartment_included: letter.apartment_included,
        check: letter.check,
        to_inn,
    })
}

/// Адрес для письма: из обращения («д. 59» точнее, чем дом «57-63»); если он набран от руки не по форме — адрес дома из реестра.
pub fn letter_address(d: &AppealDetail) -> &str {
    let house_address = d.house.as_ref().map_or("", |h| h.address.as_str());
    match d.address.as_deref() {
        Some(own) if !own.is_empty() && (own.contains(", д. ") || house_address.is_empty()) => own,
        _ => house_address,
    }
}

/// `POST /api/appeals/{id}/draft`: черновик письма.
pub async fn draft(
    State(app): State<AppState>,
    Path(appeal_id): Path<String>,
    body: Body,
) -> ApiResult<Json<Draft>> {
    let appeal_id = path_int(&appeal_id, "Номер обращения")?;
    let request = parse_body(&body)?;
    let db = app.pool.get().await?;
    let d = appeal_detail(&db, &app, appeal_id).await?;
    let today = db::today_of(&db).await?;
    // получатель: УК дома, а если инспектор выбрал её вручную — выбранная
    let mut uk: Option<(String, Uk)> = d.house.as_ref().and_then(|h| h.uk.as_ref()).map(|uk| {
        (
            uk.inn.clone(),
            Uk {
                name: Some(uk.name.clone()),
                email: uk.email.clone(),
            },
        )
    });
    if let Some(inn) = &request.uk_inn {
        uk = db::opt(
            &db,
            "select inn, name, email from companies where inn = $1",
            &[inn],
        )
        .await?
        .map(|r| {
            Ok::<_, ApiError>((
                r.try_get("inn")?,
                Uk {
                    name: r.try_get("name")?,
                    email: r.try_get("email")?,
                },
            ))
        })
        .transpose()?;
    }
    let problem = app
        .types
        .describe(&d.problem.code, d.topic.as_deref().unwrap_or(""));
    // в письме — адрес из обращения («д. 59» точнее, чем дом «57-63»); если он набран от руки не по форме — адрес дома из реестра
    let house_address = d.house.as_ref().map_or("", |h| h.address.as_str());
    let address = match d.address.as_deref() {
        Some(own) if !own.is_empty() && (own.contains(", д. ") || house_address.is_empty()) => own,
        _ => house_address,
    };
    let about = d.problem.about.as_deref().unwrap_or("");
    let (to_inn, uk) = match uk {
        Some((inn, uk)) => (Some(inn), Some(uk)),
        None => (None, None),
    };
    let kind: DraftKind = request
        .kind
        .parse()
        .map_err(|_| ApiError::bad_request("Неизвестный вид письма"))?;
    let draft = match kind {
        DraftKind::UkRequest => letter_draft(
            letters::uk_request(
                &problem,
                address,
                d.apartment.as_deref(),
                uk.as_ref(),
                today,
                app.types.cfg().uk_answer_days,
                about,
            ),
            to_inn,
        ),
        DraftKind::InfoLetter => letter_draft(
            letters::info_letter(&problem, address, uk.as_ref(), about),
            to_inn,
        ),
        DraftKind::CitizenAnswer => {
            // прежний сервер на неизвестном виде ответа падал с кодом 500
            let citizen_kind: CitizenAnswerKind = match &request.citizen_kind {
                Some(raw) => raw
                    .parse()
                    .map_err(|_| ApiError::bad_request("Неизвестный вид ответа заявителю"))?,
                None => CitizenAnswerKind::UkLetterSent,
            };
            let active = d
                .house
                .as_ref()
                .map_or(&[][..], |h| h.active_prescriptions.as_slice());
            let prescription = active
                .iter()
                .find(|p| Some(p.violation_type.as_str()) == d.topic.as_deref())
                .or(active.first());
            // своей проверки нет — заявителю сообщаем дату проверки, назначенной по другому обращению этого дома
            let knm = d
                .state
                .as_ref()
                .and_then(|s| s.knm_date)
                .or_else(|| earliest_knm(&d.related_open).and_then(|o| o.knm_date));
            // шаги цепочки «КНМ → предписание → проверка»: даты берутся из журнала этого обращения
            let logged = |kind: EventType, key: &str| {
                d.events
                    .iter()
                    .rev()
                    .find(|e| e.r#type == kind)
                    .and_then(|e| iso_date(e.payload.get(key)))
            };
            let (knm, deadline) = match citizen_kind {
                CitizenAnswerKind::KnmNoViolation => (logged(EventType::KnmDone, "date"), None),
                CitizenAnswerKind::PrescriptionIssued => (
                    logged(EventType::KnmDone, "date"),
                    logged(EventType::PrescriptionIssued, "deadline"),
                ),
                CitizenAnswerKind::PrescriptionDone => (logged(EventType::PrescriptionChecked, "date"), None),
                CitizenAnswerKind::PrescriptionNotDone => (
                    logged(EventType::PrescriptionChecked, "date"),
                    // новое предписание уже выдано — его срок; иначе срока в ответе пока нет
                    d.events
                        .iter()
                        .rev()
                        .take_while(|e| e.r#type != EventType::PrescriptionChecked)
                        .find(|e| e.r#type == EventType::PrescriptionIssued)
                        .and_then(|e| iso_date(e.payload.get("deadline"))),
                ),
                _ => (knm, prescription.map(|p| p.deadline_date)),
            };
            let answer = letters::citizen_answer(
                match citizen_kind {
                    CitizenAnswerKind::UkLetterSent => CitizenKind::UkLetterSent,
                    CitizenAnswerKind::KnmPlanned => CitizenKind::KnmPlanned,
                    CitizenAnswerKind::PrescriptionActive => CitizenKind::PrescriptionActive,
                    CitizenAnswerKind::KnmNoViolation => CitizenKind::KnmNoViolation,
                    CitizenAnswerKind::PrescriptionIssued => CitizenKind::PrescriptionIssued,
                    CitizenAnswerKind::PrescriptionDone => CitizenKind::PrescriptionDone,
                    CitizenAnswerKind::PrescriptionNotDone => CitizenKind::PrescriptionNotDone,
                },
                address,
                uk.as_ref().and_then(|uk| uk.name.as_deref()).unwrap_or(""),
                knm,
                deadline,
            );
            Draft::CitizenAnswer(CitizenAnswerDraft {
                kind: citizen_kind,
                title: answer.title,
                body: answer.body,
                to_inn: None, // получатель — заявитель
            })
        }
    };
    Ok(Json(draft))
}

/// `POST /api/letters/batch`: общий запрос в одну управляющую компанию по нескольким обращениям.
/// Отправку отмечают как обычно — действием `uk_request_sent` в каждом обращении.
pub async fn batch_draft(State(app): State<AppState>, Json(body): Json<BatchDraftBody>) -> ApiResult<Json<LetterDraft>> {
    if body.appeal_ids.len() < 2 {
        return Err(ApiError::bad_request("Для общего запроса нужно хотя бы два обращения"));
    }
    if body.appeal_ids.len() > 30 {
        return Err(ApiError::bad_request("В одном запросе — не больше 30 обращений"));
    }
    let db = app.pool.get().await?;
    let today = db::today_of(&db).await?;
    let mut items = Vec::new();
    let mut company: Option<(String, Uk)> = None;
    for &id in &body.appeal_ids {
        let d = appeal_detail(&db, &app, id).await?;
        if !d.is_open {
            return Err(ApiError::bad_request(format!("Обращение № {id} уже закрыто")));
        }
        let Some(uk) = d.house.as_ref().and_then(|h| h.uk.as_ref()) else {
            return Err(ApiError::bad_request(format!("У дома обращения № {id} не найдена управляющая компания")));
        };
        match &company {
            Some((inn, _)) if *inn != uk.inn => {
                return Err(ApiError::bad_request("Обращения относятся к разным управляющим компаниям"));
            }
            Some(_) => {}
            None => company = Some((uk.inn.clone(), Uk { name: Some(uk.name.clone()), email: uk.email.clone() })),
        }
        let problem = app.types.describe(&d.problem.code, d.topic.as_deref().unwrap_or(""));
        let house_address = d.house.as_ref().map_or("", |h| h.address.as_str());
        let address = match d.address.as_deref() {
            Some(own) if !own.is_empty() && (own.contains(", д. ") || house_address.is_empty()) => own,
            _ => house_address,
        };
        let place = match d.apartment.as_deref().filter(|a| !a.is_empty()) {
            Some(apartment) if problem.apartment => format!("{address}, кв. {apartment}"),
            _ => address.to_string(),
        };
        let about = d.problem.about.clone().filter(|a| !a.is_empty()).unwrap_or_else(|| problem.request.about.clone());
        items.push(BatchItem { about, place, attachments: problem.request.attachments.clone() });
    }
    let (inn, uk) = company.ok_or_else(|| ApiError::bad_request("Нет обращений"))?;
    let letter = letters::uk_request_batch(&items, Some(&uk), today, app.types.cfg().uk_answer_days);
    match letter_draft(letter, Some(inn)) {
        Draft::Letter(l) => Ok(Json(l)),
        Draft::CitizenAnswer(_) => Err(ApiError::internal("общий запрос собрался не письмом")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_defaults() {
        let request = parse_body(&Body::parse(b"{}").expect("объект")).expect("тело");
        assert_eq!(
            (request.kind.as_str(), request.citizen_kind, request.uk_inn),
            ("uk_request", None, None)
        );
        let body = Body::parse(
            br#"{"kind": "citizen_answer", "citizen_kind": "knm_planned", "uk_inn": ""}"#,
        )
        .expect("объект");
        let request = parse_body(&body).expect("тело");
        assert_eq!(request.kind.parse(), Ok(DraftKind::CitizenAnswer));
        assert_eq!(request.citizen_kind.as_deref(), Some("knm_planned"));
        // пустой ИНН — УК не выбрана
        assert_eq!(request.uk_inn, None);
        // вид письма со значением по умолчанию пустым быть не может
        assert!(parse_body(&Body::parse(br#"{"kind": null}"#).expect("объект")).is_err());
    }
}
