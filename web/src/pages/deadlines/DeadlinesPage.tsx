// Экран «Сроки»: что истекает у инспектора или у всего отдела. Заменяет календарь, который инспектор ведёт сам.
import { useState } from "react";
import { Link } from "react-router-dom";
import { useDeadlines } from "../../api/hooks";
import type { DeadlineItem } from "../../api/types";
import { fmtDayMonth, fmtNumber, parseDate, plural } from "../../lib/format";
import { useInspector } from "../../state/inspector";
import { Badge, Card, DemoTag, Empty, ErrorBox, Loading, Notice, Section, Segmented } from "../../ui";
import "./deadlines.css";

type Scope = "mine" | "all";
type Period = 7 | 14 | 30;

const SCOPES: { value: Scope; label: string }[] = [
  { value: "mine", label: "Мои" },
  { value: "all", label: "Все" },
];
const PERIODS: { value: Period; label: string }[] = [
  { value: 7, label: "7 дней" },
  { value: 14, label: "14 дней" },
  { value: 30, label: "30 дней" },
];
const WEEKDAYS = ["воскресенье", "понедельник", "вторник", "среда", "четверг", "пятница", "суббота"];

/** Сроки, ради которых нужно ехать на место: их видно в списке среди кабинетных. */
const VISIT_KINDS: ReadonlySet<DeadlineItem["kind"]> = new Set<DeadlineItem["kind"]>(["контрольное мероприятие", "проверка предписания"]);

interface Group {
  key: string;
  title: string;
  /** дата и день недели рядом с заголовком */
  note: string | null;
  overdue: boolean;
  items: DeadlineItem[];
}

const sroki = (n: number) => plural(n, "срок", "срока", "сроков");

/** Сначала всё просроченное одной группой, дальше по дням. Сервер отдаёт список по возрастанию даты. */
function groupByDay(items: DeadlineItem[]): Group[] {
  const overdue: DeadlineItem[] = [];
  const days = new Map<string, Group>();
  for (const it of items) {
    if (it.overdue) {
      overdue.push(it);
      continue;
    }
    let group = days.get(it.date);
    if (!group) {
      const weekday = WEEKDAYS[parseDate(it.date).getDay()];
      const near = it.days === 0 ? "Сегодня" : it.days === 1 ? "Завтра" : null;
      group = {
        key: it.date,
        title: near ?? fmtDayMonth(it.date),
        note: near ? `${fmtDayMonth(it.date)}, ${weekday}` : weekday,
        overdue: false,
        items: [],
      };
      days.set(it.date, group);
    }
    group.items.push(it);
  }
  const groups = [...days.values()];
  if (overdue.length) groups.unshift({ key: "overdue", title: "Просрочено", note: null, overdue: true, items: overdue });
  return groups;
}

/** Дни считает сервер от своего «сегодня», часы компьютера здесь не участвуют. */
function daysText(days: number): string {
  if (days < 0) return `просрочено на ${-days} ${plural(-days, "день", "дня", "дней")}`;
  if (days === 0) return "сегодня";
  return `${plural(days, "остался", "осталось", "осталось")} ${days} ${plural(days, "день", "дня", "дней")}`;
}

function daysTone(days: number): "critical" | "serious" | "warning" | "neutral" {
  return days < 0 ? "critical" : days <= 3 ? "serious" : days <= 7 ? "warning" : "neutral";
}

function DeadlineRow({ item }: { item: DeadlineItem }) {
  const to = item.appeal_id != null ? `/plan/${item.appeal_id}` : item.house_id != null ? `/houses/${item.house_id}` : null;
  const ref = item.appeal_id != null ? `обращение № ${item.appeal_id}` : item.prescription_id ? `предписание ${item.prescription_id}` : null;
  const visit = VISIT_KINDS.has(item.kind);
  const body = (
    <>
      <span><Badge tone={visit ? "info" : "neutral"} title={visit ? "Выезд на место" : undefined}>{item.kind}</Badge></span>
      <span className="deadlines__address">
        {item.address ?? <span className="muted">адрес не указан</span>}
        {item.title ? <span className="secondary"> · {item.title}</span> : null}
      </span>
      <span className="deadlines__ref">{ref}{item.demo ? <DemoTag /> : null}</span>
      <span className="deadlines__days"><Badge tone={daysTone(item.days)}>{daysText(item.days)}</Badge></span>
    </>
  );
  return <li>{to ? <Link className="deadlines__row" to={to}>{body}</Link> : <div className="deadlines__row">{body}</div>}</li>;
}

export function DeadlinesPage() {
  const { inspectorId } = useInspector();
  const [scope, setScope] = useState<Scope>("mine");
  const [period, setPeriod] = useState<Period>(14);
  const deadlines = useDeadlines(period, scope === "mine" ? inspectorId : undefined);
  const data = deadlines.data;

  return (
    <div className="page">
      <div className="spread">
        <h1>Сроки</h1>
        <div className="row">
          <Segmented label="Чьи сроки" value={scope} onChange={setScope} options={SCOPES} />
          <Segmented label="Период" value={period} onChange={setPeriod} options={PERIODS} />
        </div>
      </div>

      {deadlines.isPending ? <Loading /> : null}
      {deadlines.isError ? <ErrorBox error={deadlines.error} /> : null}

      {data && data.total === 0 ? (
        <Empty>{scope === "mine" ? "У вас" : "В отделе"} нет сроков на ближайшие {period} дней, просроченных тоже нет.</Empty>
      ) : null}

      {data && data.total > 0 ? (
        <>
          <p className="deadlines__summary">
            Всего <strong>{fmtNumber(data.total)}</strong> {sroki(data.total)} до {fmtDayMonth(data.until)}
            {data.overdue > 0 ? <>, из них просрочено — <strong className="deadlines__overdue">{fmtNumber(data.overdue)}</strong></> : ", просроченных нет"}.
          </p>
          {data.items.length < data.total ? (
            <Notice>
              Показаны ближайшие {fmtNumber(data.items.length)} из {fmtNumber(data.total)}. Чтобы увидеть остальные, выберите период короче или «Мои».
            </Notice>
          ) : null}
          {groupByDay(data.items).map((g) => (
            <Section
              key={g.key}
              title={<>
                <span className={g.overdue ? "deadlines__overdue" : undefined}>{g.title}</span>
                {g.note ? <span className="deadlines__day-note">{g.note}</span> : null}
              </>}
              action={<span className="deadlines__count num">{g.items.length} {sroki(g.items.length)}</span>}
            >
              <Card flat>
                <ul className="deadlines__list">
                  {g.items.map((it, i) => <DeadlineRow key={`${it.kind}-${it.appeal_id ?? it.prescription_id ?? i}`} item={it} />)}
                </ul>
              </Card>
            </Section>
          ))}
        </>
      ) : null}
    </div>
  );
}
