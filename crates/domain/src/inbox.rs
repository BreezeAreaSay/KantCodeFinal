//! «Входящие» администратора: в какой колонке лежит обращение и можно ли закрыть его как «устранено».
//!
//! Путь обращения: поступило → администратор пишет запрос в УК и в администрацию муниципалитета (срок ответа —
//! три рабочих дня по производственному календарю) → получен ответ с доказательствами (фото или акт) → устранено: ответ гражданину и закрытие /
//! не устранено или ответа нет: передать инспектору округа. Этап берётся из журнала действий, отдельно не хранится.

use chrono::NaiveDate;

use crate::districts;
use crate::letters::{MINISTRY, fmt_date};

/// Колонка «Входящих».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    /// Запросов ещё нет.
    New,
    /// Запросы отправлены, срок ответа не вышел.
    Waiting,
    /// Ответ получен: администратор решает, что дальше.
    Answered,
    /// Срок ответа вышел, ответа нет.
    Overdue,
}

/// Доказательства, приложенные к ответу.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Evidence {
    Photo,
    Act,
    None,
}

impl Evidence {
    /// Из значения в журнале: `photo`, `act`; всё остальное — доказательств нет.
    pub fn parse(s: &str) -> Evidence {
        match s {
            "photo" => Evidence::Photo,
            "act" => Evidence::Act,
            _ => Evidence::None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Evidence::Photo => "photo",
            Evidence::Act => "act",
            Evidence::None => "none",
        }
    }

    /// Закрыть как «устранено» можно только с доказательствами.
    pub fn allows_closing(self) -> bool {
        self != Evidence::None
    }
}

/// Отправленный запрос: когда и до какого дня ждём ответ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sent {
    pub date: NaiveDate,
    pub due: NaiveDate,
}

/// Полученный ответ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received {
    pub date: NaiveDate,
    /// Кто ответил: `uk` или `omsu`.
    pub from: String,
    pub evidence: Evidence,
    pub note: String,
}

/// Запись журнала, которая важна для «Входящих».
pub struct Entry<'a> {
    pub kind: &'a str,
    pub date: NaiveDate,
    pub due: Option<NaiveDate>,
    pub from: &'a str,
    pub evidence: &'a str,
    pub note: &'a str,
}

/// Что сделал администратор по обращению: свёртка журнала.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Journal {
    pub uk: Option<Sent>,
    pub omsu: Option<Sent>,
    pub answer: Option<Received>,
}

impl Journal {
    /// Учитывает запись журнала; записи подаются по порядку.
    pub fn push(&mut self, e: &Entry<'_>) {
        let sent = |e: &Entry<'_>| e.due.map(|due| Sent { date: e.date, due });
        match e.kind {
            "uk_request_sent" => self.uk = sent(e).or(self.uk),
            "omsu_request_sent" => self.omsu = sent(e).or(self.omsu),
            "answer_received" => {
                self.answer = Some(Received {
                    date: e.date,
                    from: e.from.to_string(),
                    evidence: Evidence::parse(e.evidence),
                    note: e.note.to_string(),
                });
            }
            // обращение вернули в работу: круг «запрос — ответ» начинается заново
            "reopened" => *self = Journal::default(),
            _ => {}
        }
    }

    /// Отправлен ли хотя бы один запрос.
    pub fn requested(&self) -> bool {
        self.uk.is_some() || self.omsu.is_some()
    }

    /// До какого дня ждём ответ: пока не вышел срок последнего из отправленных запросов.
    pub fn wait_due(&self) -> Option<NaiveDate> {
        [self.uk, self.omsu].into_iter().flatten().map(|s| s.due).max()
    }

    /// Колонка на день `today`. Ответ получен — колонка не зависит от срока.
    pub fn phase(&self, today: NaiveDate) -> Phase {
        if self.answer.is_some() {
            Phase::Answered
        } else {
            match self.wait_due() {
                None => Phase::New,
                Some(due) if due < today => Phase::Overdue,
                Some(_) => Phase::Waiting,
            }
        }
    }
}

/// Сколько рабочих дней от `from` до `to`: `to` позже — положительно, раньше — отрицательно, тот же день — ноль.
/// Считается по тому же производственному календарю, что и срок ответа ([`crate::letters::add_workdays`]): выходные,
/// праздники и перенесённые дни не в счёт, рабочие субботы в счёт.
pub fn workdays_between(from: NaiveDate, to: NaiveDate) -> i64 {
    if to < from {
        return -workdays_between(to, from);
    }
    let calendar = crate::calendar::current();
    let mut n = 0;
    let mut d = from;
    while d < to {
        let Some(next) = d.succ_opt() else { break };
        d = next;
        if calendar.is_workday(d) {
            n += 1;
        }
    }
    n
}

/// Администрация муниципалитета как адресат: название по округу. Почту подставляет справочник `config/omsu.json`.
pub fn administration_name(code: &str) -> Option<String> {
    let i = districts::index_of(code)?;
    if code == districts::CITY {
        return Some("Администрация городского округа «Город Калининград»".to_string());
    }
    let name = districts::DISTRICTS[i].1;
    // «Гурьевский» → «Гурьевского»: у всех названий окончание «-ий» или «-ой»
    let stem = name.strip_suffix("ий").or_else(|| name.strip_suffix("ой")).unwrap_or(name);
    Some(format!("Администрация {stem}ого округа"))
}

/// Ответ заявителю, когда нарушение устранено: подстановка адреса, компании и вида подтверждения в шаблон.
pub fn fixed_answer(address: &str, uk_name: &str, evidence: Evidence, answered: Option<NaiveDate>) -> String {
    let who = if uk_name.is_empty() { String::new() } else { format!(" управляющей организацией {uk_name}") };
    let proof = match evidence {
        Evidence::Photo => " Устранение подтверждено фотоматериалами.",
        Evidence::Act => " Устранение подтверждено актом.",
        Evidence::None => "",
    };
    let when = answered.map(|d| format!(" (ответ получен {})", fmt_date(d))).unwrap_or_default();
    format!(
        "{MINISTRY} (далее — Министерство), рассмотрев Ваше обращение, сообщает следующее.\n\n\
         По изложенным в обращении фактам Министерством запрошена информация. Установлено, что указанное Вами нарушение \
         в многоквартирном доме по адресу: {address} устранено{who}{when}.{proof}\n\n\
         Рассмотрение обращения завершено."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        s.parse().expect("дата")
    }

    fn entry<'a>(kind: &'a str, date: &str, due: Option<&str>) -> Entry<'a> {
        Entry { kind, date: day(date), due: due.map(day), from: "uk", evidence: "photo", note: "" }
    }

    #[test]
    fn journal_moves_through_columns() {
        let mut j = Journal::default();
        assert_eq!(j.phase(day("2026-11-17")), Phase::New);
        // понедельник: запрос в УК, срок — четверг
        j.push(&entry("uk_request_sent", "2026-11-16", Some("2026-11-19")));
        assert_eq!(j.phase(day("2026-11-19")), Phase::Waiting);
        assert_eq!(j.phase(day("2026-11-20")), Phase::Overdue);
        // запрос в администрацию отправили позже: ждём до его срока
        j.push(&entry("omsu_request_sent", "2026-11-17", Some("2026-11-20")));
        assert_eq!(j.phase(day("2026-11-20")), Phase::Waiting);
        assert_eq!(j.phase(day("2026-11-21")), Phase::Overdue);
        assert_eq!(j.wait_due(), Some(day("2026-11-20")));
        // ответ закрывает вопрос о сроке
        j.push(&entry("answer_received", "2026-11-25", None));
        assert_eq!(j.phase(day("2026-11-30")), Phase::Answered);
        assert_eq!(j.answer.as_ref().map(|a| a.evidence), Some(Evidence::Photo));
        // возврат в работу начинает круг заново
        j.push(&entry("reopened", "2026-12-01", None));
        assert_eq!(j.phase(day("2026-12-01")), Phase::New);
    }

    #[test]
    fn only_proven_answers_can_close() {
        assert!(Evidence::parse("photo").allows_closing() && Evidence::parse("act").allows_closing());
        assert!(!Evidence::parse("none").allows_closing() && !Evidence::parse("").allows_closing());
    }

    #[test]
    fn workdays_skip_weekends() {
        // пятница → понедельник: один рабочий день
        assert_eq!(workdays_between(day("2026-11-20"), day("2026-11-23")), 1);
        assert_eq!(workdays_between(day("2026-11-16"), day("2026-11-19")), 3);
        assert_eq!(workdays_between(day("2026-11-19"), day("2026-11-16")), -3);
        assert_eq!(workdays_between(day("2026-11-21"), day("2026-11-22")), 0);
        // 4 ноября — праздник: от вторника 3 ноября до четверга 5 ноября один рабочий день
        assert_eq!(workdays_between(day("2026-11-03"), day("2026-11-05")), 1);
    }

    #[test]
    fn administration_names() {
        assert_eq!(administration_name("27701").as_deref(), Some("Администрация городского округа «Город Калининград»"));
        assert_eq!(administration_name("27507").as_deref(), Some("Администрация Гурьевского округа"));
        assert_eq!(administration_name("27730").as_deref(), Some("Администрация Советского округа"));
        assert_eq!(administration_name("00000"), None);
    }

    #[test]
    fn fixed_answer_names_proof() {
        let text = fixed_answer("ул. Кирова, д. 59", "ООО «Дом»", Evidence::Act, Some(day("2026-11-25")));
        assert!(text.contains("устранено управляющей организацией ООО «Дом» (ответ получен 25.11.2026)"));
        assert!(text.contains("подтверждено актом"));
    }
}
