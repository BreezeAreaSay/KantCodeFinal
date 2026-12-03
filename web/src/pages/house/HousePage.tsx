// Карточка дома: кто управляет, что по дому уже было и что открыто сейчас.
import { useState } from "react";
import { Link, useParams } from "react-router-dom";
import { useHouse, useMeta } from "../../api/hooks";
import type { HouseDetail, ManagementRecord, TimelineItem } from "../../api/types";
import { fmtDate, fmtNumber } from "../../lib/format";
import { Badge, Card, DaysLeft, DemoTag, Empty, ErrorBox, Loading, Section, Segmented, SeverityBadge } from "../../ui";
import { PrescriptionStatus, RatingBadge } from "../companies/badges";
import { MonthlyChart } from "../companies/MonthlyChart";
import { Stat } from "../companies/Stat";
import "./house.css";

type KindFilter = "all" | TimelineItem["kind"];

const KINDS: { value: KindFilter; label: string; empty: string }[] = [
  { value: "all", label: "Всё", empty: "По дому пока ничего не записано." },
  { value: "обращение", label: "Обращения", empty: "Обращений по дому в ленте нет." },
  { value: "действие", label: "Действия", empty: "Действий инспекторов по дому нет." },
  { value: "дело", label: "Дела", empty: "Дел по дому в реестре нет." },
  { value: "предписание", label: "Предписания", empty: "Предписаний по дому нет." },
];

/** Сервер отдаёт в ленте не больше стольких записей. */

const notGiven = (text: string) => <span className="muted">{text}</span>;

export function HousePage() {
  const { houseId } = useParams();
  const id = houseId && /^\d+$/.test(houseId) ? Number(houseId) : null;
  const house = useHouse(id);
  const meta = useMeta();
  const [kind, setKind] = useState<KindFilter>("all");

  if (id == null) return <div className="page"><Empty>Дом не найден: в адресе страницы нет его номера.</Empty></div>;
  if (house.isPending) return <div className="page"><Loading /></div>;
  if (house.isError) return <div className="page"><ErrorBox error={house.error} /></div>;
  const h = house.data;

  const about = [h.territory?.trim() || null, h.year_built ? `${h.year_built} года постройки` : "год постройки не указан"].filter(Boolean).join(" · ");
  const shownTimeline = kind === "all" ? h.timeline : h.timeline.filter((t) => t.kind === kind);
  const kindOptions = KINDS.map((k) => {
    const n = k.value === "all" ? h.timeline.length : h.timeline.filter((t) => t.kind === k.value).length;
    return { value: k.value, label: `${k.label} · ${n}` };
  });

  return (
    <div className="page">
      <div className="house__head">
        <h1>{h.address}</h1>
        <p className="house__sub">{about}</p>
        {h.aliases.length ? (
          <p className="house__small">
            В обращениях этот дом пишут и так: {h.aliases.slice(0, 6).join("; ")}{h.aliases.length > 6 ? ` и ещё ${h.aliases.length - 6}` : ""}
          </p>
        ) : null}
      </div>

      <div className="house__cols">
        <Section title="Управляющая компания">
          <Card><Company h={h} /></Card>
        </Section>
        <Section title="Обращения по дому">
          <Card>
            <div className="stack">
              <div className="house__stats">
                <Stat label="Обращений за 90 дней" value={fmtNumber(h.stats.appeals_90d)} />
                <Stat label="Жильцов за 90 дней" value={fmtNumber(h.stats.applicants_90d)} hint="разных заявителей" />
                <Stat label="Всего обращений" value={fmtNumber(h.stats.appeals_total)} hint={h.stats.first_appeal ? `первое — ${fmtDate(h.stats.first_appeal)}` : undefined} />
              </div>
              <div>
                <div className="house__small">Главные темы за 90 дней</div>
                {h.stats.topics_90d.length ? (
                  <ul>
                    {h.stats.topics_90d.map((t) => <li key={t.topic}>{t.topic || "Без темы"} — {fmtNumber(t.n)}</li>)}
                  </ul>
                ) : notGiven("обращений не было")}
              </div>
            </div>
          </Card>
        </Section>
      </div>

      <Section title="Кто управлял домом">
        {h.management_history.length ? (
          <Card flat>
            <table className="table house__table">
              <thead>
                <tr><th>Компания</th><th>Начало</th><th>Окончание</th><th>Причина исключения</th></tr>
              </thead>
              <tbody>
                {h.management_history.map((m, i) => (
                  <tr key={i}>
                    <td>{m.uk_inn ? <Link to={`/companies/${m.uk_inn}`}>{m.uk_name || `ИНН ${m.uk_inn}`}</Link> : m.uk_name || notGiven("не указана")}</td>
                    <td className="nowrap num">{fmtDate(m.start_date)}</td>
                    <td><ManagementEnd m={m} /></td>
                    <td>{m.exclusion_basis || <span className="muted">—</span>}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </Card>
        ) : (
          <Card><Empty>В реестре лицензий нет сведений о том, кто управлял домом.</Empty></Card>
        )}
      </Section>

      <Section title="Действующие предписания">
        {h.active_prescriptions.length ? (
          <Card flat>
            <table className="table house__table">
              <thead>
                <tr><th>Требование</th><th>Срок</th><th>Проверка</th><th>Статус</th></tr>
              </thead>
              <tbody>
                {h.active_prescriptions.map((p) => (
                  <tr key={p.id}>
                    <td>
                      <div>{p.requirement}</div>
                      <div className="house__line">
                        <span className="house__small">{p.violation_type} · {p.id} · выдано {fmtDate(p.issued_date)}</span>
                        {p.is_demo ? <DemoTag /> : null}
                      </div>
                    </td>
                    <td className="nowrap num">{fmtDate(p.deadline_date)}</td>
                    <td className="nowrap num">{p.check_date ? fmtDate(p.check_date) : notGiven("не назначена")}</td>
                    <td><PrescriptionStatus status={p.status} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </Card>
        ) : (
          <Card><Empty>Действующих предписаний по дому нет.</Empty></Card>
        )}
      </Section>

      <MonthlyChart title="Обращения по дому по месяцам" data={h.monthly} until={meta.data?.today} emptyText="За последние два года обращений по дому не было." />

      <Section title="Открытые обращения">
        {h.open_appeals.length ? (
          <Card flat>
            <table className="table house__table">
              <thead>
                <tr><th>Проблема</th><th>Тяжесть</th><th>Срок ответа заявителю</th><th>Поступило</th></tr>
              </thead>
              <tbody>
                {h.open_appeals.map((a) => (
                  <tr key={a.id}>
                    <td>
                      <Link to={`/plan/${a.id}`}>{a.problem.label}</Link>
                      {a.text ? <div className="house__small">{a.text}</div> : null}
                    </td>
                    <td><SeverityBadge severity={a.severity} label={a.severity_label} /></td>
                    <td><DaysLeft days={a.days_left} /></td>
                    <td className="nowrap num">{fmtDate(a.received)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </Card>
        ) : (
          <Card><Empty>Открытых обращений по дому нет.</Empty></Card>
        )}
      </Section>

      <Section title="Вся лента дома" action={<Segmented label="Что показывать в ленте" value={kind} onChange={setKind} options={kindOptions} />}>
        {shownTimeline.length ? (
          <Card flat>
            <table className="table house__table">
              <thead>
                <tr><th>Дата</th><th>Вид</th><th>Что было</th></tr>
              </thead>
              <tbody>
                {shownTimeline.map((t, i) => <TimelineRow key={`${t.kind}-${t.appeal_id ?? ""}-${t.date ?? ""}-${i}`} t={t} />)}
              </tbody>
            </table>
          </Card>
        ) : (
          <Card><Empty>{KINDS.find((k) => k.value === kind)?.empty}</Empty></Card>
        )}
        {h.timeline_total > h.timeline.length ? <p className="house__small">Показаны последние {h.timeline.length} из {fmtNumber(h.timeline_total)} записей; более ранние здесь не показаны.</p> : null}
      </Section>
    </div>
  );
}

function Company({ h }: { h: HouseDetail }) {
  const note = h.uk_note && h.uk_note !== "нет" ? h.uk_note : null;
  if (!h.uk) {
    return (
      <div className="stack">
        <p>Управляющая компания неизвестна{h.management_history.length ? "" : ": в реестре лицензий дом не найден"}.</p>
        {note ? <p className="house__small">Откуда сведения: {note}</p> : null}
      </div>
    );
  }
  const uk = h.uk;
  return (
    <div className="stack">
      <Link to={`/companies/${uk.inn}`} className="house__uk-name">{uk.name || `ИНН ${uk.inn}`}</Link>
      <dl className="kv house__kv">
        <dt>Почта</dt><dd>{uk.email ? <a href={`mailto:${uk.email}`}>{uk.email}</a> : notGiven("не указана")}</dd>
        <dt>Телефон</dt><dd>{uk.phone?.trim() || notGiven("не указан")}</dd>
        <dt>Рейтинг</dt>
        <dd>
          {uk.rating_score != null ? (
            <span className="row">
              <RatingBadge score={uk.rating_score} />
              {uk.rating_rank != null ? <span className="secondary">место {fmtNumber(uk.rating_rank)}</span> : null}
            </span>
          ) : notGiven("нет: в мониторинге компания не найдена")}
        </dd>
      </dl>
      {note ? <p className="house__small">Откуда сведения: {note}</p> : null}
    </div>
  );
}

/** Окончание управления: дата окончания, а если дом исключали из реестра — ещё и дата исключения. */
function ManagementEnd({ m }: { m: ManagementRecord }) {
  if (!m.end_date && !m.excluded_date) return <span className="muted">—</span>;
  return (
    <>
      {m.end_date ? <div className="nowrap num">{fmtDate(m.end_date)}</div> : null}
      {m.excluded_date ? <div className={m.end_date ? "house__small" : undefined}>исключён из реестра {fmtDate(m.excluded_date)}</div> : null}
    </>
  );
}

function TimelineRow({ t }: { t: TimelineItem }) {
  return (
    <tr>
      <td className="nowrap num">{t.date ? fmtDate(t.date) : notGiven("без даты")}</td>
      <td><Badge>{t.kind}</Badge></td>
      <td>
        <div className="house__line">
          <span className="house__title">{t.title || "Без заголовка"}</span>
          {t.kind === "обращение" && t.open ? <Badge tone="info">открыто</Badge> : null}
          {t.demo ? <DemoTag /> : null}
        </div>
        {t.text ? <p>{t.text}</p> : null}
        {t.kind === "обращение" && t.answer ? <p className="house__answer"><span className="house__answer-label">Ответ ведомства.</span> {t.answer}</p> : null}
      </td>
    </tr>
  );
}
