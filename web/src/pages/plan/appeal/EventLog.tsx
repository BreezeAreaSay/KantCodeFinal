// Журнал действий по обращению: дата, что сделано, примечание. Новые записи сверху.
import { useMeta } from "../../../api/hooks";
import type { AppealDetail, AppealEvent, Meta } from "../../../api/types";
import { fmtDate } from "../../../lib/format";
import { Card, Empty, Section } from "../../../ui";
import { inspectorName } from "./labels";

/** Примечание к записи: собирается из полей действия, которые сохранил сервер. */
function eventNote(e: AppealEvent, meta: Meta | undefined): string {
  const p = e.payload ?? {};
  const str = (key: string) => (typeof p[key] === "string" ? (p[key] as string).trim() : "");
  const parts: string[] = [];
  switch (e.type) {
    case "uk_request_sent":
    case "uk_letter_sent": {
      const to = [str("to_name"), str("to_email")].filter(Boolean).join(", ");
      if (to) parts.push(`Кому: ${to}`);
      if (e.due_date) parts.push(`Срок ответа — до ${fmtDate(e.due_date)}`);
      break;
    }
    case "uk_answered":
      parts.push(p.fixed ? "Нарушение устранено" : "Нарушение не устранено");
      break;
    case "citizen_answered": {
      parts.push(p.final ? "Итоговый ответ" : "Промежуточный ответ");
      const kind = meta?.citizen_answer_kinds[str("kind")];
      if (kind) parts.push(kind);
      break;
    }
    case "knm_planned":
      if (str("date")) parts.push(`Дата проверки — ${fmtDate(str("date"))}`);
      break;
    case "priority_adjusted": {
      const delta = Number(p.delta) || 0;
      if (delta) parts.push(`${delta > 0 ? "Поднято" : "Опущено"} на ${Math.abs(delta)}`);
      break;
    }
    case "problem_changed": {
      const label = meta?.problem_types.find((t) => t.code === p.code)?.label ?? str("code");
      if (label) parts.push(`Новый тип: ${label}`);
      break;
    }
    case "assigned":
      if (p.inspector != null) parts.push(`Кому: ${inspectorName(meta?.inspectors, Number(p.inspector))}`);
      break;
    case "closed":
      if (str("result")) parts.push(str("result"));
      break;
  }
  if (str("note")) parts.push(str("note"));
  return parts.map((s) => s.replace(/\.+$/, "")).join(". ");
}

export function EventLog({ appeal }: { appeal: AppealDetail }) {
  const meta = useMeta().data;
  const events = [...appeal.events].reverse();
  return (
    <Card>
      <Section title="Журнал действий">
        {events.length === 0 ? <Empty>Действий по обращению пока не было</Empty> : (
          <table className="table appeal__log">
            <thead>
              <tr><th>Дата</th><th>Что сделано</th><th>Примечание</th></tr>
            </thead>
            <tbody>
              {events.map((e) => {
                const note = eventNote(e, meta);
                const letter = typeof e.payload?.body === "string" ? e.payload.body : "";
                return (
                  <tr key={e.id}>
                    <td className="nowrap">{fmtDate(e.date)}</td>
                    <td>
                      <div>{e.title}</div>
                      {e.author != null ? <div className="appeal__small">{inspectorName(meta?.inspectors, e.author)}</div> : null}
                    </td>
                    <td>
                      {note ? <div className="appeal__wrap">{note}</div> : null}
                      {letter ? (
                        <details className="appeal__details">
                          <summary>Текст письма</summary>
                          <div className="appeal__text">{letter}</div>
                        </details>
                      ) : null}
                      {!note && !letter ? <span className="muted">—</span> : null}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </Section>
    </Card>
  );
}
