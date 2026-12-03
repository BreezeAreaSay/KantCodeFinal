// Строка очереди: что случилось, где, сколько осталось до срока ответа и почему обращение стоит на этом месте.
import type { ComponentProps, KeyboardEvent } from "react";
import type { CitizenStatus, QueueItem, UkStatus } from "../../../api/types";
import { fmtDate } from "../../../lib/format";
import { Badge, DaysLeft, ReasonList, SeverityBadge } from "../../../ui";

type Tone = NonNullable<ComponentProps<typeof Badge>["tone"]>;

const UK_START: UkStatus = "нет запроса";
const CITIZEN_START: CitizenStatus = "нет ответа";
const UK_TONE: Record<UkStatus, Tone> = {
  "нет запроса": "neutral",
  "письмо направлено": "info",
  "ждём ответ": "info",
  "ответа нет, срок вышел": "critical",
  "устранено": "good",
  "не устранено": "serious",
};
const CITIZEN_TONE: Record<CitizenStatus, Tone> = {
  "нет ответа": "neutral",
  "промежуточный ответ": "info",
  "итоговый ответ": "good",
};

export function QueueRow({ item, selected, onSelect }: { item: QueueItem; selected: boolean; onSelect: (id: number) => void }) {
  const pick = () => onSelect(item.id);

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      pick();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      const li = e.currentTarget.parentElement;
      const next = e.key === "ArrowDown" ? li?.nextElementSibling : li?.previousElementSibling;
      const row = next?.querySelector<HTMLElement>(".queue__row");
      if (row) {
        e.preventDefault();
        row.focus();
      }
    }
  };

  const showUk = item.uk_status !== UK_START;
  const showCitizen = item.citizen_status !== CITIZEN_START;

  return (
    <li>
      <div
        data-appeal={item.id}
        className={`queue__row${selected ? " queue__row--selected" : ""}`}
        role="button"
        tabIndex={0}
        aria-current={selected ? "true" : undefined}
        onClick={pick}
        onKeyDown={onKeyDown}
      >
        <div className="queue__line">
          <span className="queue__problem">{item.problem.label}</span>
          <SeverityBadge severity={item.severity} label={item.severity_label} />
        </div>
        <div className="queue__line">
          <span className="queue__address">{item.address ?? "Адрес не указан"}</span>
          <span className="queue__due">
            <span className="queue__score" title="Балл приоритета: сумма баллов всех причин">
              приоритет <span className="num">{item.score}</span>
            </span>
            <DaysLeft days={item.days_left} />
          </span>
        </div>
        <p className="queue__text">{item.text}</p>
        <ReasonList reasons={item.reasons} limit={2} />
        {showUk || showCitizen ? (
          <div className="queue__tracks">
            {showUk ? (
              <Badge tone={UK_TONE[item.uk_status]} title={item.uk_due ? `Срок ответа управляющей компании — ${fmtDate(item.uk_due)}` : undefined}>
                УК: {item.uk_status}
              </Badge>
            ) : null}
            {showCitizen ? <Badge tone={CITIZEN_TONE[item.citizen_status]}>Заявителю: {item.citizen_status}</Badge> : null}
          </div>
        ) : null}
      </div>
    </li>
  );
}
