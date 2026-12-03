// Шапка обращения: что случилось, где, кому назначено и две дорожки состояния — заявитель и управляющая компания.
import type { ReactNode } from "react";
import { Link } from "react-router-dom";
import { useMeta } from "../../../api/hooks";
import type { AppealDetail } from "../../../api/types";
import { fmtDate } from "../../../lib/format";
import { Card, DaysLeft, Notice, SeverityBadge } from "../../../ui";
import { CITIZEN_TONE, UK_TONE, inspectorName, type Tone } from "./labels";

function Track({ label, status, tone, note }: { label: string; status: string; tone: Tone; note?: string | null }) {
  return (
    <div className={`appeal__track appeal__track--${tone}`}>
      <div className="appeal__track-label">{label}</div>
      <div className="appeal__track-status">{status}</div>
      {note ? <div className="appeal__track-note">{note}</div> : null}
    </div>
  );
}

function ClosedNotice({ appeal }: { appeal: AppealDetail }) {
  if (appeal.is_open) {
    return <Notice tone="warning">Обращение не стоит в очереди: приоритет и сроки по нему не рассчитаны, действия недоступны.</Notice>;
  }
  const closed = [...appeal.events].reverse().find((e) => e.type === "closed");
  const result = typeof closed?.payload?.result === "string" ? closed.payload.result.trim().replace(/\.+$/, "") : "";
  return (
    <Notice>
      <strong>Обращение закрыто{closed ? ` ${fmtDate(closed.date)}` : ""}.</strong>{" "}
      {result ? `Чем закончилось: ${result}. ` : ""}Действия по нему недоступны.
    </Notice>
  );
}

export function AppealHeader({ appeal, children }: { appeal: AppealDetail; children?: ReactNode }) {
  const meta = useMeta();
  const s = appeal.state;
  const active = appeal.is_open && s != null;
  const severity = s?.severity ?? appeal.problem.severity;
  const severityLabel = s?.severity_label ?? meta.data?.severity_labels[String(severity)] ?? "тяжесть не определена";
  const topic = appeal.topic && appeal.topic !== appeal.problem.label ? appeal.topic : null;
  const address = appeal.address ?? appeal.house?.address ?? null;

  return (
    <Card className="appeal__header">
      <div className="appeal__title-row">
        <div className="appeal__title-text">
          <div className="appeal__overline">Обращение № {appeal.id}{topic ? ` · тема «${topic}»` : ""}</div>
          <h2>{appeal.problem.label}</h2>
        </div>
        <div className="appeal__badges">
          <SeverityBadge severity={severity} label={severityLabel} />
          {active && s.citizen_status !== "итоговый ответ" ? <DaysLeft days={s.days_left} /> : null}
        </div>
      </div>

      <ul className="appeal__meta">
        <li>
          {appeal.house ? <Link to={`/houses/${appeal.house.id}`}>{address ?? appeal.house.address}</Link> : address ?? <span className="muted">адрес не указан</span>}
        </li>
        <li><span className="muted">Поступило</span> {fmtDate(appeal.received)}</li>
        <li><span className="muted">Канал</span> {appeal.source || "не указан"}</li>
        <li><span className="muted">Назначено</span> {inspectorName(meta.data?.inspectors, appeal.assignee)}</li>
      </ul>

      {active ? null : <ClosedNotice appeal={appeal} />}

      {s ? (
        <div className="appeal__tracks">
          <Track
            label="Заявитель"
            status={s.citizen_status}
            tone={CITIZEN_TONE[s.citizen_status] ?? "neutral"}
            note={`Срок ответа — ${fmtDate(s.reply_due)}`}
          />
          <Track
            label="Управляющая компания"
            status={s.uk_status}
            tone={UK_TONE[s.uk_status] ?? "neutral"}
            note={
              s.uk_due
                ? (s.uk_status === "ответа нет, срок вышел" ? `Срок ответа вышел ${fmtDate(s.uk_due)}` : `Ждём ответ до ${fmtDate(s.uk_due)}`)
                : appeal.house?.uk?.name ?? "Компания дома неизвестна"
            }
          />
          {s.knm_date ? <Track label="Проверка" status={`назначена на ${fmtDate(s.knm_date)}`} tone="info" /> : null}
        </div>
      ) : null}

      {children}
    </Card>
  );
}
