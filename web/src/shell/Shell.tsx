// Шапка и общая рамка страницы.
import { NavLink, Outlet } from "react-router-dom";
import { useMeta } from "../api/hooks";
import { fmtDate } from "../lib/format";
import { useInspector } from "../state/inspector";
import { Select } from "../ui";
import "./shell.css";

const NAV = [
  { to: "/plan", label: "План на день" },
  { to: "/deadlines", label: "Сроки" },
  { to: "/visits", label: "Выезды" },
  { to: "/companies", label: "Управляющие компании" },
  { to: "/load", label: "Нагрузка" },
];

export function Shell() {
  const meta = useMeta();
  const { inspectorId, setInspectorId } = useInspector();
  return (
    <div className="shell">
      <header className="shell__header">
        <NavLink to="/plan" className="shell__brand">Помощник инспектора</NavLink>
        <nav className="shell__nav" aria-label="Разделы">
          {NAV.map((n) => <NavLink key={n.to} to={n.to}>{n.label}</NavLink>)}
        </nav>
        <div className="shell__side">
          {meta.data ? <span title="Дата прототипа: последний день в данных">Сегодня {fmtDate(meta.data.today)}</span> : null}
          <Select aria-label="Кто работает" value={inspectorId} onChange={(e) => setInspectorId(Number(e.target.value))}>
            {(meta.data?.inspectors ?? [{ id: inspectorId, name: `Инспектор ${inspectorId}` }]).map((i) => <option key={i.id} value={i.id}>{i.name}</option>)}
          </Select>
        </div>
      </header>
      <main className="shell__main"><Outlet /></main>
    </div>
  );
}
