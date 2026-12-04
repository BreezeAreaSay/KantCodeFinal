//! Письма: собираются из шаблона, а не пишутся моделью. Образцы и источники — docs/zapros-v-uk.md.

use std::fmt;
use std::str::FromStr;

use chrono::{Datelike, NaiveDate};
use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize, Serializer};

use crate::anonymize::leaks;
use crate::problems::Problem;

pub const MINISTRY: &str = "Министерство регионального контроля (надзора) Калининградской области";

/// Дата в письме: «20.11.2026».
pub(crate) fn fmt_date(d: NaiveDate) -> String {
    format!("{:02}.{:02}.{}", d.day(), d.month(), d.year())
}

/// Дата через `n` рабочих дней после `d` (суббота и воскресенье не считаются, праздники не учитываются).
pub fn add_workdays(mut d: NaiveDate, mut n: i32) -> NaiveDate {
    while n > 0 {
        let Some(next) = d.succ_opt() else { break };
        d = next;
        if d.weekday().num_days_from_monday() < 5 {
            n -= 1;
        }
    }
    d
}

/// Управляющая компания как адресат письма.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Uk {
    pub name: Option<String>,
    pub email: Option<String>,
}

impl Uk {
    fn name_of(uk: Option<&Uk>) -> String {
        uk.and_then(|u| u.name.clone()).unwrap_or_default()
    }

    fn email_of(uk: Option<&Uk>) -> String {
        uk.and_then(|u| u.email.clone()).unwrap_or_default()
    }
}

/// Вид письма в управляющую компанию.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LetterKind {
    UkRequest,
    InfoLetter,
}

/// Черновик письма в управляющую компанию.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Letter {
    pub kind: LetterKind,
    pub to_name: String,
    pub to_email: String,
    pub subject: String,
    pub body: String,
    /// Срок ответа; у информационного письма его нет.
    pub due_date: Option<NaiveDate>,
    /// Попал ли номер квартиры в текст.
    pub apartment_included: bool,
    /// Что в тексте осталось лишнего, см. [`leaks`]. Пусто — чисто.
    pub check: Vec<String>,
}

fn check(body: &str, allow_apartment: bool) -> Vec<String> {
    leaks(body, allow_apartment)
        .into_iter()
        .map(String::from)
        .collect()
}

/// Уточняющий запрос. `about` — формулировка сути от модели; если она пустая, берётся из типа проблемы.
/// `answer_days` — срок ответа в рабочих днях (в конфиге `uk_answer_days`, в Python по умолчанию 3).
pub fn uk_request(
    problem: &Problem,
    address: &str,
    apartment: Option<&str>,
    uk: Option<&Uk>,
    today: NaiveDate,
    answer_days: i32,
    about: &str,
) -> Letter {
    let req = &problem.request;
    let deadline = add_workdays(today, answer_days);
    let apartment = apartment.filter(|a| !a.is_empty());
    let place = match apartment {
        Some(apartment) if problem.apartment => format!("{address}, кв. {apartment}"),
        _ => address.to_string(),
    };
    let about = if about.is_empty() {
        req.about.as_str()
    } else {
        about
    };
    let mut lines = vec![
        "О предоставлении информации".to_string(),
        String::new(),
        format!(
            "В {MINISTRY} (далее — Министерство) поступило обращение по вопросу {about} \
             в многоквартирном доме по адресу: {place}."
        ),
        String::new(),
        format!(
            "В целях рассмотрения обращения прошу в срок до {} сообщить:",
            fmt_date(deadline)
        ),
    ];
    lines.extend(
        req.questions
            .iter()
            .enumerate()
            .map(|(i, q)| format!("{}. {q}", i + 1)),
    );
    lines.push(String::new());
    lines.push(format!(
        "К ответу прошу приложить подтверждающие материалы: {}.",
        req.attachments
    ));
    let body = lines.join("\n");
    Letter {
        kind: LetterKind::UkRequest,
        to_name: Uk::name_of(uk),
        to_email: Uk::email_of(uk),
        subject: "О предоставлении информации".to_string(),
        check: check(&body, problem.apartment),
        body,
        due_date: Some(deadline),
        apartment_included: problem.apartment && apartment.is_some(),
    }
}

/// Одно обращение в общем запросе: суть, адрес (с квартирой, если она нужна) и что приложить к ответу.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchItem {
    pub about: String,
    pub place: String,
    pub attachments: String,
}

/// Общий запрос в одну управляющую компанию по нескольким обращениям: перечень адресов с сутью
/// и одни вопросы на все. Вопросы — общие для любой проблемы, приложения — все разные из обращений.
pub fn uk_request_batch(items: &[BatchItem], uk: Option<&Uk>, today: NaiveDate, answer_days: i32) -> Letter {
    let deadline = add_workdays(today, answer_days);
    let mut lines = vec![
        "О предоставлении информации".to_string(),
        String::new(),
        format!(
            "В {MINISTRY} (далее — Министерство) поступили обращения по многоквартирным домам, \
             которые обслуживает Ваша организация:"
        ),
    ];
    lines.extend(items.iter().enumerate().map(|(i, it)| format!("{}. По вопросу {} — {}.", i + 1, it.about, it.place)));
    lines.push(String::new());
    lines.push(format!(
        "В целях рассмотрения обращений прошу в срок до {} по каждому адресу сообщить:",
        fmt_date(deadline)
    ));
    lines.push("1. Подтверждается ли указанная в обращении информация.".to_string());
    lines.push("2. Какие меры приняты и когда.".to_string());
    lines.push("3. Если нарушение не устранено — причину и срок, в который оно будет устранено.".to_string());
    let mut attachments: Vec<&str> = Vec::new();
    for it in items {
        // «акт обследования и фотофиксацию» → «акт обследования», «фотофиксацию»: одинаковое не повторяем
        for part in it.attachments.split([',', ';']).flat_map(|p| p.split(" и ")).map(str::trim).filter(|p| !p.is_empty()) {
            if !attachments.contains(&part) {
                attachments.push(part);
            }
        }
    }
    if !attachments.is_empty() {
        lines.push(String::new());
        lines.push(format!("К ответу прошу приложить подтверждающие материалы: {}.", attachments.join(", ")));
    }
    let body = lines.join("\n");
    Letter {
        kind: LetterKind::UkRequest,
        to_name: Uk::name_of(uk),
        to_email: Uk::email_of(uk),
        subject: format!("О предоставлении информации по {} обращениям", items.len()),
        check: check(&body, true),
        body,
        due_date: Some(deadline),
        apartment_included: false,
    }
}

/// Информационное письмо по статье 46 закона № 248-ФЗ: когда нарушение уже не зафиксировать.
pub fn info_letter(problem: &Problem, address: &str, uk: Option<&Uk>, about: &str) -> Letter {
    let about = if about.is_empty() {
        problem.request.about.as_str()
    } else {
        about
    };
    let body = [
        "О соблюдении обязательных требований".to_string(),
        String::new(),
        format!("В {MINISTRY} поступило обращение по вопросу {about} в многоквартирном доме по адресу: {address}."),
        String::new(),
        "В соответствии со статьёй 46 Федерального закона от 31.07.2020 № 248-ФЗ «О государственном контроле (надзоре) \
         и муниципальном контроле в Российской Федерации» информирую о необходимости соблюдения обязательных требований \
         при оказании услуг по содержанию общего имущества и придомовой территории многоквартирного дома \
         и о недопущении подобных нарушений в дальнейшем."
            .to_string(),
    ]
    .join("\n");
    Letter {
        kind: LetterKind::InfoLetter,
        to_name: Uk::name_of(uk),
        to_email: Uk::email_of(uk),
        subject: "О соблюдении обязательных требований".to_string(),
        check: check(&body, false),
        body,
        due_date: None,
        apartment_included: false,
    }
}

/// Виды ответа заявителю и их названия, в порядке показа.
pub const CITIZEN_KINDS: [(&str, &str); 7] = [
    ("uk_letter_sent", "В управляющую компанию направлено письмо"),
    ("knm_planned", "Назначено контрольное мероприятие"),
    ("prescription_active", "По дому действует предписание"),
    ("knm_no_violation", "Нарушений не выявлено"),
    ("prescription_issued", "Выявлено нарушение, выдано предписание"),
    ("prescription_done", "Предписание исполнено, нарушение устранено"),
    ("prescription_not_done", "Предписание не исполнено, выдано новое"),
];

/// [`CITIZEN_KINDS`] для ответа API: объект JSON «код -> название» с тем же порядком ключей, что в Python.
#[derive(Debug, Clone, Copy, Default)]
pub struct CitizenKinds;

impl Serialize for CitizenKinds {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(CITIZEN_KINDS.len()))?;
        for (kind, title) in CITIZEN_KINDS {
            map.serialize_entry(kind, title)?;
        }
        map.end()
    }
}

/// Вид ответа заявителю: три случая, которые назвали эксперты, и четыре шага цепочки «КНМ → предписание → проверка».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CitizenKind {
    UkLetterSent,
    KnmPlanned,
    PrescriptionActive,
    KnmNoViolation,
    PrescriptionIssued,
    PrescriptionDone,
    PrescriptionNotDone,
}

impl CitizenKind {
    pub const ALL: [CitizenKind; 7] = [
        CitizenKind::UkLetterSent,
        CitizenKind::KnmPlanned,
        CitizenKind::PrescriptionActive,
        CitizenKind::KnmNoViolation,
        CitizenKind::PrescriptionIssued,
        CitizenKind::PrescriptionDone,
        CitizenKind::PrescriptionNotDone,
    ];

    /// Код вида, как в API: `uk_letter_sent`, `knm_planned`, `prescription_active`.
    pub fn as_str(self) -> &'static str {
        CITIZEN_KINDS[self as usize].0
    }

    /// Название из [`CITIZEN_KINDS`].
    pub fn title(self) -> &'static str {
        CITIZEN_KINDS[self as usize].1
    }
}

impl fmt::Display for CitizenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Вид ответа заявителю, которого нет в [`CITIZEN_KINDS`] (в Python — `ValueError`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownCitizenKind(pub String);

impl fmt::Display for UnknownCitizenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "неизвестный вид ответа заявителю: {}", self.0)
    }
}

impl std::error::Error for UnknownCitizenKind {}

impl FromStr for CitizenKind {
    type Err = UnknownCitizenKind;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        CitizenKind::ALL
            .into_iter()
            .find(|k| k.as_str() == s)
            .ok_or_else(|| UnknownCitizenKind(s.to_string()))
    }
}

/// Ответ заявителю.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CitizenAnswer {
    pub kind: CitizenKind,
    pub title: String,
    pub body: String,
}

/// Ответ заявителю для случаев, которые назвали эксперты, и для шагов цепочки «КНМ → предписание → проверка».
/// Это подстановка дат в текст, а не сочинение ответа.
/// Вид из строки запроса: `kind.parse::<CitizenKind>()`. Пустое `uk_name` — компания в тексте не называется.
/// `knm_date`: у `KnmPlanned` — день назначенной проверки, у шагов цепочки — день проведённой (проверки исполнения
/// у `PrescriptionDone` и `PrescriptionNotDone`). `prescription_deadline` — срок исполнения предписания.
pub fn citizen_answer(
    kind: CitizenKind,
    address: &str,
    uk_name: &str,
    knm_date: Option<NaiveDate>,
    prescription_deadline: Option<NaiveDate>,
) -> CitizenAnswer {
    let head = format!(
        "{MINISTRY} (далее — Министерство), рассмотрев Ваше обращение, сообщает следующее."
    );
    let who = if uk_name.is_empty() {
        String::new()
    } else {
        format!(" {uk_name}")
    };
    let text = match kind {
        CitizenKind::UkLetterSent => format!(
            "В адрес управляющей организации{who}, в управлении которой находится многоквартирный дом по адресу: {address}, \
             Министерством направлено письмо о необходимости соблюдения обязательных требований и недопущении подобных нарушений."
        ),
        CitizenKind::KnmPlanned => {
            let when = knm_date
                .map(|d| format!(" на {}", fmt_date(d)))
                .unwrap_or_default();
            format!(
                "По изложенным в обращении фактам в отношении управляющей организации{who} назначено контрольное (надзорное) \
                 мероприятие{when}. О его результатах Вам будет сообщено дополнительно."
            )
        }
        CitizenKind::PrescriptionActive => {
            let until = prescription_deadline
                .map(|d| format!(" со сроком исполнения до {}", fmt_date(d)))
                .unwrap_or_default();
            format!(
                "По указанному в обращении нарушению в многоквартирном доме по адресу: {address} управляющей организации{who} \
                 ранее выдано предписание{until}. После истечения срока Министерством будет проведена проверка его исполнения."
            )
        }
        CitizenKind::KnmNoViolation => {
            let held = knm_date
                .map(|d| format!(", проведённого {}", fmt_date(d)))
                .unwrap_or_default();
            format!(
                "По результатам контрольного (надзорного) мероприятия{held}, в отношении управляющей организации{who} по изложенным \
                 в обращении фактам нарушений обязательных требований в многоквартирном доме по адресу: {address} не выявлено."
            )
        }
        CitizenKind::PrescriptionIssued => {
            let held = knm_date
                .map(|d| format!(", проведённого {}", fmt_date(d)))
                .unwrap_or_default();
            let until = prescription_deadline
                .map(|d| format!("до {}", fmt_date(d)))
                .unwrap_or_else(|| "согласно предписанию".to_string());
            format!(
                "По результатам контрольного (надзорного) мероприятия{held}, в многоквартирном доме по адресу: {address} выявлено \
                 нарушение обязательных требований. Управляющей организации{who} выдано предписание об устранении нарушения со сроком \
                 исполнения {until}. После истечения срока Министерством будет проведена проверка его исполнения, о результатах Вам \
                 будет сообщено."
            )
        }
        CitizenKind::PrescriptionDone => {
            let held = knm_date
                .map(|d| format!(" {}", fmt_date(d)))
                .unwrap_or_default();
            format!(
                "Министерством{held} проведена проверка исполнения предписания, выданного управляющей организации{who} по нарушению \
                 в многоквартирном доме по адресу: {address}. Предписание исполнено, нарушение устранено."
            )
        }
        CitizenKind::PrescriptionNotDone => {
            let held = knm_date
                .map(|d| format!(" {}", fmt_date(d)))
                .unwrap_or_default();
            let until = prescription_deadline
                .map(|d| format!("до {}", fmt_date(d)))
                .unwrap_or_else(|| "согласно предписанию".to_string());
            format!(
                "Министерством{held} проведена проверка исполнения предписания, выданного управляющей организации{who} по нарушению \
                 в многоквартирном доме по адресу: {address}. Предписание не исполнено, управляющей организации выдано новое \
                 предписание со сроком исполнения {until}. О результатах проверки его исполнения Вам будет сообщено."
            )
        }
    };
    CitizenAnswer {
        kind,
        title: kind.title().to_string(),
        body: format!("{head}\n\n{text}"),
    }
}

#[cfg(test)]
mod batch_tests {
    use super::*;

    #[test]
    fn batch_letter_lists_every_address_once_and_merges_attachments() {
        let item = |about: &str, place: &str, att: &str| BatchItem { about: about.into(), place: place.into(), attachments: att.into() };
        let items = [
            item("отсутствия отопления", "ул. Кирова, д. 59", "акт замера температуры"),
            item("протечки кровли", "ул. Кирова, д. 61", "акт обследования и фотофиксацию"),
            item("ненадлежащей уборки", "ул. Кирова, д. 63", "акт обследования и фотофиксацию"),
        ];
        let uk = Uk { name: Some("ООО \"УЮТ\"".into()), email: Some("uk@example.ru".into()) };
        let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
        let l = uk_request_batch(&items, Some(&uk), day, 3);
        assert!(l.body.contains("1. По вопросу отсутствия отопления — ул. Кирова, д. 59."));
        assert!(l.body.contains("3. По вопросу ненадлежащей уборки — ул. Кирова, д. 63."));
        assert!(l.body.contains("материалы: акт замера температуры, акт обследования, фотофиксацию."));
        assert_eq!(l.subject, "О предоставлении информации по 3 обращениям");
        assert_eq!(l.to_email, "uk@example.ru");
        assert_eq!(l.due_date, NaiveDate::from_ymd_opt(2026, 11, 20));
    }
}
