// Список управляющих компаний: поиск по названию или ИНН, переход в карточку.
import { useEffect, useState, type MouseEvent } from "react";
import { Link, useLocation, useNavigate, useSearchParams } from "react-router-dom";
import { useCompanySearch } from "../../api/hooks";
import { fmtNumber } from "../../lib/format";
import { Card, Empty, ErrorBox, Field, Input, Loading } from "../../ui";
import { RatingBadge } from "./badges";
import "./companies.css";

/** Сервер отдаёт не больше стольких строк за раз (см. useCompanySearch). */
const PAGE_LIMIT = 30;
const TYPING_DELAY_MS = 300;

/** Значение, которое меняется не сразу, а когда ввод на время остановился. */
function useDelayed<T>(value: T, ms: number): T {
  const [delayed, setDelayed] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setDelayed(value), ms);
    return () => clearTimeout(timer);
  }, [value, ms]);
  return delayed;
}

export function CompaniesPage() {
  const navigate = useNavigate();
  const location = useLocation();
  const [params, setParams] = useSearchParams();
  const inAddress = params.get("q") ?? "";
  const [text, setText] = useState(inAddress);
  const search = useDelayed(text.trim(), TYPING_DELAY_MS);
  const companies = useCompanySearch(search);

  // Запрос хранится в адресе страницы: после возврата из карточки список остаётся тем же.
  // Пометка typed отличает адрес, который записало само поле, от перехода со стороны.
  useEffect(() => {
    if (search !== inAddress) setParams(search ? { q: search } : {}, { replace: true, state: { typed: true } });
  }, [search]); // только когда изменился сам запрос
  // Адрес сменился со стороны (например, щелчком по разделу в шапке) — подстраиваем поле.
  useEffect(() => {
    const typed = (location.state as { typed?: boolean } | null)?.typed === true;
    if (!typed && inAddress !== search) setText(inAddress);
  }, [location.key]); // только при переходе

  const openCompany = (e: MouseEvent<HTMLTableRowElement>, inn: string) => {
    // Ссылка в строке откроется сама; выделение текста мышью — не щелчок.
    if ((e.target as HTMLElement).closest("a") || window.getSelection()?.toString()) return;
    navigate(`/companies/${inn}`);
  };

  const rows = companies.data;
  return (
    <div className="page">
      <div className="companies__head">
        <h1>Управляющие компании</h1>
        <p className="companies__sub">Рейтинг — из мониторинга Народного фронта и Министерства регионального контроля на 30.06.2026.</p>
      </div>

      <div className="companies__search">
        <Field label="Поиск по названию или ИНН">
          <Input type="search" value={text} onChange={(e) => setText(e.target.value)} placeholder="Например, Дом Плюс или 3908606987" />
        </Field>
      </div>

      {rows ? (
        rows.length ? (
          <>
            <p className="companies__caption">
              {search ? `По запросу «${search}» ${rows.length >= PAGE_LIMIT ? `показаны первые ${PAGE_LIMIT}` : `найдено: ${rows.length}`}` : `Компании с наибольшим числом домов, первые ${PAGE_LIMIT}`}
              {search && rows.length >= PAGE_LIMIT ? " — чтобы найти остальные, уточните запрос" : ""}
            </p>
            <Card flat>
              <table className={`table companies__table${companies.isPlaceholderData ? " companies__table--stale" : ""}`}>
                <thead>
                  <tr>
                    <th>Название</th>
                    <th>Территория</th>
                    <th className="num">Домов</th>
                    <th>Рейтинг</th>
                    <th>Почта</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((c) => (
                    <tr key={c.inn} className="is-clickable" onClick={(e) => openCompany(e, c.inn)}>
                      <td>
                        <Link to={`/companies/${c.inn}`}>{c.name}</Link>
                        <div className="companies__inn">ИНН {c.inn}</div>
                      </td>
                      <td>{c.territory || <span className="muted">—</span>}</td>
                      <td className="num">{fmtNumber(c.houses_count)}</td>
                      <td><RatingBadge score={c.rating_score} /></td>
                      <td>{c.email || <span className="muted">—</span>}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </Card>
          </>
        ) : (
          <Empty>По запросу «{search}» компаний не нашлось. Проверьте название или введите ИНН.</Empty>
        )
      ) : companies.isError ? (
        <ErrorBox error={companies.error} />
      ) : (
        <Loading />
      )}
    </div>
  );
}
