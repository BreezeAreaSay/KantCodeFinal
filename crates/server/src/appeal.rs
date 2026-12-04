//! Карточка обращения: само обращение, состояние, подсказки, дом с историей и следующий шаг.

use axum::Json;
use axum::extract::{Path, State};
use chrono::NaiveDate;
use deadpool_postgres::GenericClient;
use inspector_domain::MatchedBy;
use inspector_domain::steps::{self, Chain, Related, StepState, ddmm};
use inspector_dto::{
    AppealDetail, AppealEvent, AppealStage, AppealProblem, AppealState, ChainStatus, CitizenAnswerKind, CitizenStatus, DraftKind,
    EventType,
    Hint, HintSuggest, NextStep, ProblemRef, Reason, RelatedAppeal, Severity,
};
use tokio_postgres::types::Json as PgJson;

use crate::app::{self, App, AppState, ddmmyyyy, event_title};
use crate::db;
use crate::error::{ApiError, ApiResult};
use crate::houses::{house_summary, house_timeline};
use crate::params::path_int;

/// Другие открытые обращения по тому же дому, от большего балла к меньшему. `problem` — код типа и тема
/// обращения, чью карточку смотрят.
async fn related_open(
    db: &impl GenericClient,
    app: &App,
    appeal_id: i64,
    house_id: Option<i64>,
    problem: (Option<&str>, Option<&str>),
) -> ApiResult<Vec<RelatedAppeal>> {
    let Some(house_id) = house_id.filter(|&id| id != 0) else {
        return Ok(Vec::new());
    };
    db::rows(
        db,
        "select a.id, a.received, a.problem_code, a.subsubject, a.assignee, s.severity, s.days_left,
                s.uk_status, s.uk_due, s.citizen_status, s.knm_date
           from appeal_state s join appeals a on a.id = s.appeal_id
           where a.is_open and a.house_id = $1 and a.id <> $2 order by s.score desc, a.received, a.id",
        &[&house_id, &appeal_id],
    )
    .await?
    .iter()
    .map(|r| {
        let code: Option<String> = r.try_get("problem_code")?;
        let topic: Option<String> = r.try_get("subsubject")?;
        Ok(RelatedAppeal {
            id: r.try_get("id")?,
            received: r.try_get("received")?,
            same_problem: app.same_problem((code.as_deref(), topic.as_deref()), problem),
            problem: ProblemRef {
                label: app.problem_label(code.as_deref(), topic.as_deref()),
                code: code.unwrap_or_default(),
            },
            assignee: r.try_get("assignee")?,
            severity: app.severity(r.try_get("severity")?)?.0,
            days_left: r.try_get("days_left")?,
            uk_status: app::uk_status(r.try_get("uk_status")?)?,
            uk_due: r.try_get("uk_due")?,
            citizen_status: app::citizen_status(r.try_get("citizen_status")?)?,
            knm_date: r.try_get("knm_date")?,
        })
    })
    .collect()
}

/// Обращение дома с самой ранней назначенной проверкой: её дату можно сообщить и другим заявителям.
pub fn earliest_knm(related: &[RelatedAppeal]) -> Option<&RelatedAppeal> {
    // при равных датах — первое по списку, как `min` в Python
    related
        .iter()
        .filter(|o| o.knm_date.is_some())
        .min_by_key(|o| o.knm_date)
}

fn hint(code: &str, text: String, citizen_kind: Option<CitizenAnswerKind>) -> Hint {
    Hint {
        code: code.to_string(),
        text,
        suggest: citizen_kind.map(|kind| HintSuggest {
            draft: DraftKind::CitizenAnswer,
            citizen_kind: Some(kind),
        }),
    }
}

/// Карточка обращения. Нет такого обращения — ошибка 404.
pub async fn appeal_detail(
    db: &impl GenericClient,
    app: &App,
    appeal_id: i64,
) -> ApiResult<AppealDetail> {
    let Some(a) = db::opt(
        db,
        "select id, source, received, subject, subsubject, house_id, address, applicant, description, answer, apartment,
                problem_code, problem_by, problem_about, is_open, assignee, stage
           from appeals where id = $1",
        &[&appeal_id],
    )
    .await?
    else {
        return Err(ApiError::not_found("Обращение не найдено"));
    };
    let today = db::today_of(db).await?;
    let s = db::opt(
        db,
        "select as_of, score, severity, days_left, reasons, uk_status, citizen_status, uk_due, knm_date, inspect_due,
                chain_status, presc_number, presc_deadline, presc_check
           from appeal_state where appeal_id = $1",
        &[&appeal_id],
    )
    .await?;
    let received: NaiveDate = a.try_get("received")?;
    let topic: Option<String> = a.try_get("subsubject")?;
    let code: Option<String> = a.try_get("problem_code")?;
    let house_id: Option<i64> = a.try_get("house_id")?;
    let is_open: bool = a.try_get("is_open")?;
    let problem = app.types.describe(
        code.as_deref().unwrap_or(""),
        topic.as_deref().unwrap_or(""),
    );
    let house = house_summary(db, house_id, today).await?;
    let events = db::rows(
        db,
        "select id, type, payload, author, event_date, due_date from events where appeal_id = $1 order by id",
        &[&appeal_id],
    )
    .await?;
    let related = related_open(
        db,
        app,
        appeal_id,
        house_id,
        (code.as_deref(), topic.as_deref()),
    )
    .await?;
    let reply_due = app.reply_due(received);
    let state = s
        .map(|s| {
            let (severity, severity_label) = app.severity(s.try_get("severity")?)?;
            let as_of: NaiveDate = s.try_get("as_of")?;
            let inspect_due = app.inspect_due(
                s.try_get("inspect_due")?,
                received,
                code.as_deref(),
                topic.as_deref(),
            );
            Ok::<_, ApiError>(AppealState {
                score: s.try_get("score")?,
                severity,
                severity_label,
                days_left: s.try_get("days_left")?,
                reply_due,
                inspect_due,
                inspect_days_left: (inspect_due - as_of).num_days() as i32,
                reasons: s.try_get::<_, PgJson<Vec<Reason>>>("reasons")?.0,
                uk_status: app::uk_status(s.try_get("uk_status")?)?,
                citizen_status: app::citizen_status(s.try_get("citizen_status")?)?,
                uk_due: s.try_get("uk_due")?,
                knm_date: s.try_get("knm_date")?,
                chain: {
                    let raw: String = s.try_get("chain_status")?;
                    raw.parse().map_err(|_| ApiError::internal(format!("В базе неизвестный статус цепочки: «{raw}»")))?
                },
                prescription_number: s.try_get("presc_number")?,
                prescription_deadline: s.try_get("presc_deadline")?,
                prescription_check: s.try_get("presc_check")?,
            })
        })
        .transpose()?;
    let related_brief: Vec<Related<'_>> = related
        .iter()
        .map(|o| Related {
            id: o.id,
            same_problem: o.same_problem,
            uk_status: o.uk_status.as_str(),
        })
        .collect();

    let mut hints = Vec::new();
    if let (true, Some(state)) = (is_open, &state) {
        // подсказки о соседних обращениях нужны, пока по этому своего запроса и своей проверки нет
        let asked = (state.uk_status.as_str() == "нет запроса")
            .then(|| steps::pending_same(&related_brief))
            .flatten();
        if let Some(asked) = asked.map(|i| &related[i]) {
            hints.push(hint(
                "house_request_pending",
                format!(
                    "По этому дому уже отправлен запрос в УК по такой же проблеме (обращение № {}, ждём ответ до {}). Второй запрос не нужен: ответ подойдёт и для этого обращения.",
                    asked.id,
                    ddmm(asked.uk_due)
                ),
                None,
            ));
        }
        let knm = if state.knm_date.is_some() {
            None
        } else {
            earliest_knm(&related)
        };
        if let Some(knm) = knm {
            hints.push(hint(
                "house_knm_planned",
                format!(
                    "По этому дому назначена проверка на {} (обращение № {}). Заявителю можно сообщить её дату.",
                    ddmm(knm.knm_date),
                    knm.id
                ),
                Some(CitizenAnswerKind::KnmPlanned),
            ));
        }
    }
    if let Some(house) = &house {
        // предписание, выданное из этого же обращения, — не «чужое»: о нём говорит цепочка проверок
        let same = house
            .active_prescriptions
            .iter()
            .filter(|p| p.appeal_id != Some(appeal_id))
            .find(|p| Some(p.violation_type.as_str()) == topic.as_deref());
        if let Some(p) = same {
            hints.push(hint(
                "prescription_same",
                format!(
                    "По дому действует предписание по такому же нарушению, срок до {}. Заявителю можно сообщить срок предписания и дату проверки.",
                    ddmmyyyy(p.deadline_date)
                ),
                Some(CitizenAnswerKind::PrescriptionActive),
            ));
        }
        let others = house.stats.applicants_90d - 1;
        if others > 0 {
            hints.push(hint(
                "others",
                format!("За 90 дней на дом жаловались ещё {others} чел. Посмотрите историю дома: возможно, это одна проблема."),
                None,
            ));
        }
        if house.uk.is_none() {
            hints.push(hint(
                "no_uk",
                "Управляющая компания дома в справочнике не найдена: выберите её вручную."
                    .to_string(),
                None,
            ));
        }
    }
    // заявителя стоит известить о предписании, пока оно действует: готовый ответ — одной кнопкой
    // …пока ему не сообщили: после последнего предписания уже есть ответ заявителю
    let told = {
        let kinds: Vec<String> = events.iter().filter_map(|e| e.try_get::<_, String>("type").ok()).collect();
        let last = kinds.iter().rposition(|k| k == "prescription_issued");
        last.is_some_and(|at| kinds[at..].iter().any(|k| k == "citizen_answered"))
    };
    if let (true, Some(state)) = (is_open, &state)
        && state.chain == ChainStatus::Active
        && state.citizen_status != CitizenStatus::Final
        && !told
    {
        let until = state.prescription_deadline.map(|d| format!(" со сроком до {}", ddmmyyyy(d))).unwrap_or_default();
        hints.push(hint(
            "prescription_issued",
            format!("Выдано предписание{until}. Заявителю можно сообщить об этом: шаблон ответа готов."),
            Some(CitizenAnswerKind::PrescriptionIssued),
        ));
    }
    if problem.norm_days.is_some() && !problem.norm_verified {
        hints.push(hint(
            "norm_unverified",
            "Нормативный срок для этого типа проблемы записан предварительно и требует сверки с документом.".to_string(),
            None,
        ));
    }

    let next_step = match (is_open, &state) {
        (true, Some(state)) => {
            // итог заявителю — отдельная строка: пока ему не ответили окончательно, цепочка ведёт инспектора шаг за шагом
            let by_chain = (state.citizen_status != CitizenStatus::Final)
                .then(|| {
                    steps::chain_step(
                        &Chain {
                            status: state.chain.as_str(),
                            number: state.prescription_number.as_deref(),
                            deadline: state.prescription_deadline,
                            check: state.prescription_check,
                        },
                        state.knm_date,
                        today,
                        reply_due,
                    )
                })
                .flatten();
            let step = by_chain.unwrap_or_else(|| {
                steps::next_step(
                    &StepState {
                        uk_status: state.uk_status.as_str(),
                        citizen_status: state.citizen_status.as_str(),
                        uk_due: state.uk_due,
                        knm_date: state.knm_date,
                    },
                    house
                        .as_ref()
                        .and_then(|h| h.uk.as_ref())
                        .map(|uk| uk.name.as_str()),
                    &related_brief,
                    reply_due,
                )
            });
            Some(NextStep {
                code: step
                    .code
                    .parse()
                    .map_err(|_| ApiError::internal("Неизвестный следующий шаг"))?,
                title: step.title,
                why: step.why,
            })
        }
        _ => None,
    };
    let severity = u8::try_from(problem.severity)
        .map_err(|_| ApiError::internal("Тяжесть типа проблемы вне диапазона"))?;
    Ok(AppealDetail {
        id: a.try_get("id")?,
        received,
        source: a.try_get("source")?,
        subject: a.try_get("subject")?,
        address: a.try_get("address")?,
        apartment: a.try_get("apartment")?,
        applicant: a.try_get("applicant")?,
        description: a.try_get("description")?,
        answer: a.try_get("answer")?,
        is_open,
        assignee: a.try_get("assignee")?,
        stage: if a.try_get::<_, String>("stage")? == "admin" { AppealStage::Admin } else { AppealStage::Inspector },
        problem: AppealProblem {
            code: problem.code,
            label: problem.label,
            severity: Severity(severity),
            norm_days: problem.norm_days,
            norm_text: problem.norm_text,
            norm_verified: problem.norm_verified,
            norm_source: problem.norm_source,
            apartment: problem.apartment,
            matched_by: match problem.matched_by {
                MatchedBy::Text => "текст",
                MatchedBy::Saved => "сохранено",
                MatchedBy::Topic => "тема",
            }
            .to_string(),
            matched_fragment: problem.matched_fragment,
            determined_by: a.try_get("problem_by")?,
            about: a.try_get("problem_about")?,
        },
        state,
        hints,
        events: events
            .iter()
            .map(|e| {
                let raw: &str = e.try_get("type")?;
                let kind: EventType = raw.parse().map_err(|_| {
                    ApiError::internal(format!("В журнале неизвестное действие: «{raw}»"))
                })?;
                Ok(AppealEvent {
                    id: e.try_get("id")?,
                    r#type: kind,
                    title: event_title(kind).to_string(),
                    payload: e.try_get("payload")?,
                    author: e.try_get("author")?,
                    date: e.try_get("event_date")?,
                    due_date: e.try_get("due_date")?,
                })
            })
            .collect::<ApiResult<_>>()?,
        house_timeline: house_timeline(db, house_id, 40, Some(appeal_id)).await?,
        house,
        related_open: related,
        next_step,
        topic,
        personal_data_found: None,
    })
}

/// `GET /api/appeals/{id}`: карточка обращения с историей дома.
pub async fn get_appeal(
    State(app): State<AppState>,
    Path(appeal_id): Path<String>,
) -> ApiResult<Json<AppealDetail>> {
    let appeal_id = path_int(&appeal_id, "Номер обращения")?;
    let db = app.pool.get().await?;
    Ok(Json(appeal_detail(&db, &app, appeal_id).await?))
}
