// Дом обращения: управляющая компания, жалобы за 90 дней, предписания, кто управлял домом и лента событий.
import { Link } from "react-router-dom";
import { useMeta } from "../../../api/hooks";
import type { AppealDetail, HouseSummary, ManagementRecord, Prescription, TimelineItem } from "../../../api/types";
import { fmtDate, plural } from "../../../lib/format";
import { Badge, Card, DemoTag, Section } from "../../../ui";
import type { Tone } from "./labels";

const TIMELINE_LIMIT = 12;
const HISTORY_LIMIT = 3;

const KIND_TONE: Record<TimelineItem["kind"], Tone> = {
  "обращение": "neutral",
  "действие": "info",
  "дело": "serious",
  "предписание": "warning",
};

function Company({ house }: { house: HouseSummary }) {
  const uk = house.uk;
  const note = house.uk_note && house.uk_note !== "нет" ? house.uk_note : null;
  if (!uk) {
    return (
      <div className="appeal__part">
        <div className="appeal__subtitle">Управляющая компания</div>
        <p>Управляющая компания дома неизвестна.</p>
        <p className="appeal__small">{note ? `Что известно: ${note}.` : "В справочнике для этого дома записи нет."} Компанию можно выбрать вручную в окне письма.</p>
      </div>
    );
  }
  return (
    <div className="appeal__part">
      <div className="appeal__subtitle">Управляющая компания</div>
      <p><Link to={`/companies/${uk.inn}`}>{uk.name}</Link></p>
      <dl className="kv">
        <dt>Почта</dt><dd className="appeal__wrap">{uk.email ?? "нет в справочнике"}</dd>
        <dt>Телефон</dt><dd>{uk.phone ?? "нет в справочнике"}</dd>
        <dt>Рейтинг</dt>
        <dd>{uk.rating_score != null ? `${uk.rating_score} из 100${uk.rating_rank != null ? `, ${uk.rating_rank}-е место` : ""}` : "нет"}</dd>
      </dl>
      {note ? <p className="appeal__small">Откуда сведения: {note}</p> : null}
    </div>
  );
}

function Stats({ house }: { house: HouseSummary }) {
  const st = house.stats;
  return (
    <div className="appeal__part">
      <div className="appeal__subtitle">За 90 дней</div>
      {st.appeals_90d > 0 ? (
        <>
          <p>
            <strong>{st.appeals_90d}</strong> {plural(st.appeals_90d, "обращение", "обращения", "обращений")} от{" "}
            <strong>{st.applicants_90d}</strong> {plural(st.applicants_90d, "жильца", "жильцов", "жильцов")}
          </p>
          {st.topics_90d.length > 0 ? (
            <ul className="appeal__topics">
              {st.topics_90d.map((t) => <li key={t.topic}><span>{t.topic}</span><span className="num">{t.n}</span></li>)}
            </ul>
          ) : null}
        </>
      ) : (
        <p className="secondary">Обращений по дому не было.</p>
      )}
      <p className="appeal__small">
        Всего по дому: {st.appeals_total} {plural(st.appeals_total, "обращение", "обращения", "обращений")}
        {st.first_appeal ? `, первое — ${fmtDate(st.first_appeal)}` : ""}
      </p>
    </div>
  );
}

function Prescriptions({ items }: { items: Prescription[] }) {
  return (
    <div className="appeal__part">
      <div className="appeal__subtitle">Действующие предписания</div>
      {items.length === 0 ? <p className="secondary">Действующих предписаний нет.</p> : (
        <ul className="appeal__list">
          {items.map((p) => (
            <li key={p.id}>
              <div className="row">
                <Badge tone={p.status === "действует" ? "info" : "critical"}>{p.status}</Badge>
                {p.is_demo ? <DemoTag /> : null}
                <span className="appeal__small">{p.id} · {p.violation_type}</span>
              </div>
              <div>{p.requirement}</div>
              <div className="appeal__small">
                Выдано {fmtDate(p.issued_date)}, срок до {fmtDate(p.deadline_date)}{p.check_date ? `, проверка ${fmtDate(p.check_date)}` : ""}
              </div>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function period(r: ManagementRecord, today: string | undefined): string {
  const from = r.start_date ? `с ${fmtDate(r.start_date)}` : "начало неизвестно";
  if (r.end_date) return `${from} по ${fmtDate(r.end_date)}`;
  if (r.excluded_date && (!today || r.excluded_date <= today)) return from;
  return `${from} по настоящее время`;
}

function exclusion(r: ManagementRecord, today: string | undefined): string | null {
  if (!r.excluded_date) return null;
  const ahead = today != null && r.excluded_date > today;
  const what = `${ahead ? "Будет исключён" : "Исключён"} из реестра лицензий ${fmtDate(r.excluded_date)}`;
  return r.exclusion_basis ? `${what}: ${r.exclusion_basis}` : what;
}

function Management({ records }: { records: ManagementRecord[] }) {
  const today = useMeta().data?.today;
  const shown = records.slice(0, HISTORY_LIMIT);
  return (
    <div className="appeal__part">
      <div className="appeal__subtitle">Кто управлял домом</div>
      {shown.length === 0 ? <p className="secondary">Записей в реестре лицензий нет.</p> : (
        <ul className="appeal__list">
          {shown.map((r, i) => {
            const out = exclusion(r, today);
            return (
              <li key={i}>
                <div>{r.uk_inn ? <Link to={`/companies/${r.uk_inn}`}>{r.uk_name ?? `ИНН ${r.uk_inn}`}</Link> : r.uk_name ?? "компания не указана"}</div>
                <div className="appeal__small">{period(r, today)}</div>
                {out ? <div className="appeal__small">{out}</div> : null}
              </li>
            );
          })}
        </ul>
      )}
      {records.length > shown.length ? (
        <p className="appeal__small">И ещё {records.length - shown.length} {plural(records.length - shown.length, "запись", "записи", "записей")} раньше.</p>
      ) : null}
    </div>
  );
}

function Timeline({ items, houseId }: { items: TimelineItem[]; houseId: number }) {
  const shown = items.slice(0, TIMELINE_LIMIT);
  return (
    <div className="appeal__part">
      <div className="appeal__subtitle">Лента дома</div>
      {shown.length === 0 ? <p className="secondary">Других обращений, дел и предписаний по дому нет.</p> : (
        <ul className="appeal__timeline">
          {shown.map((t, i) => {
            const open = t.kind === "обращение" && t.appeal_id != null && t.open === true;
            const title = t.title || t.kind;
            return (
              <li key={i}>
                <div className="row">
                  <span className="num secondary nowrap">{fmtDate(t.date)}</span>
                  <Badge tone={KIND_TONE[t.kind] ?? "neutral"}>{t.kind}</Badge>
                  {t.demo ? <DemoTag /> : null}
                  {open ? <Badge tone="outline">в работе</Badge> : null}
                </div>
                <div className="appeal__timeline-title">{open ? <Link to={`/plan/${t.appeal_id}`}>{title}</Link> : title}</div>
                {t.text ? <div className="appeal__timeline-text">{t.text}</div> : null}
              </li>
            );
          })}
        </ul>
      )}
      <p className="appeal__small">
        {items.length > shown.length ? `Показаны последние ${shown.length} ${plural(shown.length, "запись", "записи", "записей")}. ` : ""}
        <Link to={`/houses/${houseId}`}>Вся история дома</Link>
      </p>
    </div>
  );
}

export function HouseBlock({ appeal }: { appeal: AppealDetail }) {
  const house = appeal.house;
  if (!house) {
    return (
      <Card>
        <Section title="Дом">
          <p className="secondary">Дом этого обращения в справочнике не найден: управляющей компании и истории по нему нет.</p>
        </Section>
      </Card>
    );
  }
  return (
    <Card>
      <Section title="Дом">
        <div>
          <Link to={`/houses/${house.id}`}>{house.address}</Link>
          <div className="appeal__small">
            {[house.territory, house.year_built ? `построен в ${house.year_built} году` : null].filter(Boolean).join(" · ")}
          </div>
        </div>
        <div className="appeal__house-grid">
          <Company house={house} />
          <Stats house={house} />
          <Prescriptions items={house.active_prescriptions} />
          <Management records={house.management_history} />
        </div>
        {/* Действия по самому обращению уже есть в журнале ниже: в ленте дома они были бы повтором. */}
        <Timeline items={appeal.house_timeline.filter((t) => !(t.kind === "действие" && t.appeal_id === appeal.id))} houseId={house.id} />
      </Section>
    </Card>
  );
}
