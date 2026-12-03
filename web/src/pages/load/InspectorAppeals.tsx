// Обращения одного специалиста с передачей другому. Открывается под его строкой в таблице нагрузки.
import { useState } from "react";
import { Link } from "react-router-dom";
import { useAddEvent, useQueue } from "../../api/hooks";
import type { InspectorLoad, QueueItem, UkStatus } from "../../api/types";
import { fmtNumber, plural } from "../../lib/format";
import { useInspector } from "../../state/inspector";
import { Badge, Button, Card, DaysLeft, Empty, ErrorBox, Loading, Notice, Select } from "../../ui";

const LIMIT = 30;

const UK_TONE: Record<UkStatus, "neutral" | "info" | "critical" | "good" | "serious"> = {
  "нет запроса": "neutral",
  "письмо направлено": "info",
  "ждём ответ": "info",
  "ответа нет, срок вышел": "critical",
  "устранено": "good",
  "не устранено": "serious",
};

/** Одна строка обращения. Отдельный компонент, потому что у каждой строки своё действие передачи. */
function AppealRow({ item, others, onDone }: { item: QueueItem; others: InspectorLoad[]; onDone: (message: string) => void }) {
  const { inspectorId } = useInspector();
  const [target, setTarget] = useState("");
  const transfer = useAddEvent(item.id);
  const to = others.find((i) => String(i.id) === target);

  const submit = () => {
    if (!to) return;
    transfer.mutate(
      { type: "assigned", payload: { inspector: to.id }, author: inspectorId },
      { onSuccess: () => onDone(`Обращение № ${item.id} передано: ${to.name}.`) },
    );
  };

  return (
    <tr>
      <td>
        <Link to={`/plan/${item.id}`}>{item.problem.label}</Link>
        <div className="load__address">№ {item.id} · {item.address ?? "адрес не указан"}</div>
      </td>
      <td><DaysLeft days={item.days_left} /></td>
      <td><Badge tone={UK_TONE[item.uk_status] ?? "neutral"}>{item.uk_status}</Badge></td>
      <td>
        {item.knm_date ? (
          <span className="load__fixed">Назначена проверка: такие обращения один специалист ведёт до конца</span>
        ) : transfer.isSuccess ? (
          // список обновится сам; до этого строка показывает, куда ушло обращение
          <span className="load__fixed">Передано: {to?.name ?? "другому специалисту"}</span>
        ) : (
          <div className="load__transfer">
            <Select aria-label={`Кому передать обращение № ${item.id}`} value={target} disabled={transfer.isPending} onChange={(e) => setTarget(e.target.value)}>
              <option value="">Кому передать</option>
              {others.map((i) => <option key={i.id} value={i.id}>{i.name} — {i.open} в работе</option>)}
            </Select>
            <Button disabled={!to || transfer.isPending} onClick={submit}>{transfer.isPending ? "Передаём…" : "Передать"}</Button>
            {transfer.isError ? (
              <span className="load__error" role="alert">Не удалось передать: {transfer.error instanceof Error ? transfer.error.message : "попробуйте ещё раз"}</span>
            ) : null}
          </div>
        )}
      </td>
    </tr>
  );
}

export function InspectorAppeals({ inspector, inspectors }: { inspector: InspectorLoad; inspectors: InspectorLoad[] }) {
  const queue = useQueue({ assignee: inspector.id, limit: LIMIT });
  const [done, setDone] = useState<string | null>(null);
  const others = inspectors.filter((i) => i.id !== inspector.id);
  const items = queue.data?.items ?? [];
  const total = queue.data?.total ?? 0;

  return (
    <div className="stack">
      <div className="spread">
        <h3>Обращения: {inspector.name}</h3>
        {queue.data && total > 0 ? (
          <span className="load__count">
            {total > items.length
              ? `Показаны первые ${fmtNumber(items.length)} из ${fmtNumber(total)} по приоритету`
              : `${fmtNumber(total)} ${plural(total, "обращение", "обращения", "обращений")} по приоритету`}
          </span>
        ) : null}
      </div>
      <Notice>
        Передавать можно кабинетную работу: запросы и типовые ответы. Контрольное мероприятие один специалист ведёт от начала до конца,
        поэтому обращения с назначенной проверкой остаются у него.
      </Notice>
      {done ? <p className="load__done" role="status">{done}</p> : null}

      {queue.isPending ? <Loading /> : null}
      {queue.isError ? <ErrorBox error={queue.error} /> : null}
      {queue.data && items.length === 0 ? <Empty>У специалиста нет открытых обращений.</Empty> : null}
      {items.length > 0 ? (
        <Card flat>
          <table className="table load__list">
            <thead>
              <tr>
                <th>Обращение</th>
                <th>Срок ответа</th>
                <th>Статус по УК</th>
                <th>Передать другому специалисту</th>
              </tr>
            </thead>
            <tbody>
              {items.map((it) => <AppealRow key={it.id} item={it} others={others} onDone={setDone} />)}
            </tbody>
          </table>
        </Card>
      ) : null}
    </div>
  );
}
