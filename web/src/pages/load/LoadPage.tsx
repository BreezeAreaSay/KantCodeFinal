// Экран «Нагрузка»: у кого сколько обращений в работе и кому можно передать часть кабинетной работы.
import { Fragment, useState } from "react";
import { useLoad } from "../../api/hooks";
import { fmtNumber, plural } from "../../lib/format";
import { useInspector } from "../../state/inspector";
import { Badge, Card, DemoTag, Empty, ErrorBox, Loading } from "../../ui";
import { InspectorAppeals } from "./InspectorAppeals";
import "./load.css";

/** Ноль в таблице приглушён, чтобы глаз цеплялся за ненулевые значения. */
const numClass = (n: number) => (n === 0 ? "num muted" : "num");

export function LoadPage() {
  const load = useLoad();
  const { inspectorId } = useInspector();
  const [openId, setOpenId] = useState<number | null>(null);

  if (load.isPending) return <div className="page"><h1>Нагрузка</h1><Loading /></div>;
  if (load.isError) return <div className="page"><h1>Нагрузка</h1><ErrorBox error={load.error} /></div>;

  const { inspectors, average_open: average } = load.data;
  if (inspectors.length === 0) return <div className="page"><h1>Нагрузка</h1><Empty>В отделе пока нет специалистов.</Empty></div>;

  const maxOpen = Math.max(...inspectors.map((i) => i.open));
  // у дробного числа существительное всегда в родительном падеже единственного числа: «23,4 обращения»
  const appealsWord = Number.isInteger(average) ? plural(average, "обращение", "обращения", "обращений") : "обращения";

  return (
    <div className="page">
      <h1>Нагрузка</h1>
      <p className="load__lead">
        Среднее по отделу — <strong>{fmtNumber(average)}</strong> {appealsWord} в работе на специалиста.
        Щёлкните по специалисту, чтобы увидеть его обращения и передать часть другому.
      </p>

      <Card flat>
        <table className="table load__table">
          <thead>
            <tr>
              <th>Специалист</th>
              <th>В работе</th>
              <th className="num" title="Обращения об аварии, угрозе жизни или отсутствии услуги">Срочных</th>
              <th className="num" title="Обращения, по которым срок ответа заявителю истекает в ближайшие 5 дней или уже вышел">Ответить за 5 дней</th>
              <th className="num" title="Проверки исполнения предписаний в ближайшие 7 дней">Выездов за 7 дней <DemoTag /></th>
            </tr>
          </thead>
          <tbody>
            {inspectors.map((i) => {
              const open = i.id === openId;
              const me = i.id === inspectorId;
              const share = maxOpen > 0 ? (i.open / maxOpen) * 100 : 0;
              const rowClass = ["load__row", "is-clickable", me ? "load__row--me" : "", open ? "load__row--open" : ""].filter(Boolean).join(" ");
              return (
                <Fragment key={i.id}>
                  {/* Щелчок ловит вся строка; кнопка в первой ячейке нужна, чтобы строку можно было открыть с клавиатуры. */}
                  <tr className={rowClass} onClick={() => setOpenId(open ? null : i.id)}>
                    <td>
                      <div className="row">
                        <button type="button" className="load__name" aria-expanded={open}>
                          <span className="load__caret" aria-hidden="true">{open ? "▾" : "▸"}</span>
                          {i.name}
                        </button>
                        {me ? <Badge tone="info">вы</Badge> : null}
                        {i.overloaded ? <Badge tone="serious" title="В работе заметно больше среднего по отделу">перегружен</Badge> : null}
                      </div>
                    </td>
                    <td>
                      <div className="load__open">
                        <span className="load__open-value num">{fmtNumber(i.open)}</span>
                        <div className="load__bar" aria-hidden="true"><div className="load__bar-fill" style={{ width: `${share}%` }} /></div>
                      </div>
                    </td>
                    <td className={numClass(i.urgent)}>{fmtNumber(i.urgent)}</td>
                    <td className={numClass(i.reply_soon)}>{fmtNumber(i.reply_soon)}</td>
                    <td className={numClass(i.visits_7d)}>{fmtNumber(i.visits_7d)}</td>
                  </tr>
                  {open ? (
                    <tr className="load__detail">
                      <td colSpan={5}><InspectorAppeals inspector={i} inspectors={inspectors} /></td>
                    </tr>
                  ) : null}
                </Fragment>
              );
            })}
          </tbody>
        </table>
      </Card>
    </div>
  );
}
