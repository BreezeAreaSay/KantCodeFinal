// Карточка управляющей компании: проблема в одном доме или во всей компании.
import { Fragment } from "react";
import { Link, useParams } from "react-router-dom";
import { useCompany, useMeta } from "../../api/hooks";
import type { CompanyDetail } from "../../api/types";
import { fmtMoney, fmtNumber } from "../../lib/format";
import { Badge, Card, DemoTag, Empty, ErrorBox, Loading, Section } from "../../ui";
import { PrescriptionStatus, ratingLevel } from "./badges";
import { MonthlyChart } from "./MonthlyChart";
import { Stat } from "./Stat";
import "./companies.css";

const BackLink = () => <Link to="/companies" className="companies__back">← К списку</Link>;

/** В реестре пустое поле приходит и как null, и как пустая строка. */
const filled = (s: string | null | undefined) => (s && s.trim() ? s.trim() : null);

function SiteLink({ site }: { site: string }) {
  const href = /^https?:\/\//i.test(site) ? site : `http://${site}`;
  return <a href={href} target="_blank" rel="noreferrer">{site.replace(/^https?:\/\//i, "").replace(/\/$/, "")}</a>;
}

export function CompanyPage() {
  const { inn } = useParams();
  const company = useCompany(inn);
  const meta = useMeta();

  if (company.isPending) return <div className="page"><BackLink /><Loading /></div>;
  if (company.isError) return <div className="page"><BackLink /><ErrorBox error={company.error} /></div>;
  const c = company.data;

  const fullName = filled(c.name_full);
  const territory = filled(c.territory);
  return (
    <div className="page">
      <div className="companies__head">
        <BackLink />
        <h1>{c.name}</h1>
        {fullName && fullName !== c.name ? <p className="companies__sub">{fullName}</p> : null}
        <p className="companies__sub">ИНН {c.inn}{territory ? ` · ${territory}` : ""}</p>
      </div>

      <div className="companies__cols">
        <Section title="Контакты">
          <Card><Contacts c={c} /></Card>
        </Section>
        <Section title="Рейтинг">
          <Card><Rating rating={c.rating} /></Card>
        </Section>
      </div>

      <div className="companies__tiles">
        <Card className="companies__tile"><Stat label="Домов в управлении" value={fmtNumber(c.houses_count)} /></Card>
        <Card className="companies__tile"><Stat label="Домов с обращениями за год" value={fmtNumber(c.stats.houses_with_appeals)} /></Card>
        <Card className="companies__tile"><Stat label="Обращений за год" value={fmtNumber(c.stats.appeals_365d)} /></Card>
        <Card className="companies__tile"><Stat label="Обращений за 90 дней" value={fmtNumber(c.stats.appeals_90d)} /></Card>
        <Card className="companies__tile"><Stat label="Открыто сейчас" value={fmtNumber(c.stats.open_now)} /></Card>
      </div>

      <div className="companies__cols">
        <Section title="Дела из реестра жилищного надзора за 2026 год">
          <Card>
            {c.cases.n ? (
              <dl className="kv companies__kv">
                <dt>Дел</dt><dd>{fmtNumber(c.cases.n)}</dd>
                <dt>Из них за неисполнение предписания</dt><dd>{fmtNumber(c.cases.not_fulfilled)}</dd>
                <dt>Штрафов назначено</dt><dd>{fmtMoney(c.cases.fines)}</dd>
                <dt>Штрафов оплачено</dt><dd>{fmtMoney(c.cases.paid)}</dd>
              </dl>
            ) : (
              <p className="secondary">В реестре за 2026 год дел по компании нет.</p>
            )}
          </Card>
        </Section>
        <Section title={<span className="row">Предписания <DemoTag /></span>}>
          <Card>
            {c.prescriptions.length ? (
              <dl className="kv companies__kv">
                {c.prescriptions.map((p) => (
                  <Fragment key={p.status}>
                    <dt><PrescriptionStatus status={p.status} /></dt><dd>{fmtNumber(p.n)}</dd>
                  </Fragment>
                ))}
              </dl>
            ) : (
              <p className="secondary">Предписаний по компании нет.</p>
            )}
          </Card>
        </Section>
      </div>

      <MonthlyChart title="Обращения по домам компании по месяцам" data={c.monthly} until={meta.data?.today} emptyText="За последние два года обращений по домам компании не было." />

      <Section title="Дома с наибольшим числом обращений за год">
        {c.top_houses.length ? (
          <>
            <p className="companies__caption">Жильцов — сколько разных людей писали: десять обращений от одного жильца и от десяти — разные случаи.</p>
            <Card flat>
              <table className="table companies__table">
                <thead>
                  <tr><th>Адрес</th><th className="num">Обращений</th><th className="num">Жильцов</th></tr>
                </thead>
                <tbody>
                  {c.top_houses.map((h) => (
                    <tr key={h.id}>
                      <td><Link to={`/houses/${h.id}`}>{h.address}</Link></td>
                      <td className="num">{fmtNumber(h.n)}</td>
                      <td className="num">{fmtNumber(h.applicants)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </Card>
          </>
        ) : (
          <Card><Empty>За год обращений по домам компании не было.</Empty></Card>
        )}
      </Section>
    </div>
  );
}

function Contacts({ c }: { c: CompanyDetail }) {
  const address = filled(c.legal_address);
  const phone = filled(c.phone);
  const email = filled(c.email);
  const site = filled(c.site);
  return (
    <dl className="kv companies__kv">
      <dt>Адрес</dt><dd>{address ?? <span className="muted">не указан</span>}</dd>
      <dt>Телефон</dt><dd>{phone ?? <span className="muted">не указан</span>}</dd>
      <dt>Почта</dt><dd>{email ? <a href={`mailto:${email}`}>{email}</a> : <span className="muted">не указана</span>}</dd>
      <dt>Сайт</dt><dd>{site ? <SiteLink site={site} /> : <span className="muted">не указан</span>}</dd>
    </dl>
  );
}

function Rating({ rating }: { rating: CompanyDetail["rating"] }) {
  if (!rating) return <p className="secondary">Рейтинга нет: в мониторинге компания не найдена.</p>;
  const { word, tone } = ratingLevel(rating.score);
  return (
    <div className="stack">
      <div className="companies__rating">
        <span className="companies__rating-score">{fmtNumber(rating.score)} из 100</span>
        <Badge tone={tone}>{word}</Badge>
        {rating.rank != null ? <span className="secondary">место {fmtNumber(rating.rank)} из {fmtNumber(rating.of)}</span> : null}
      </div>
      <p className="companies__sub">Источник: {rating.source}</p>
    </div>
  );
}
