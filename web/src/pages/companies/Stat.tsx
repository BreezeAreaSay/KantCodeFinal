// Число с подписью: плитки в карточке компании и сводка в карточке дома.
import type { ReactNode } from "react";
import "./companies.css";

export function Stat({ label, value, hint }: { label: string; value: ReactNode; hint?: ReactNode }) {
  return (
    <div className="companies__stat">
      <div className="companies__stat-label">{label}</div>
      <div className="companies__stat-value">{value}</div>
      {hint ? <div className="companies__stat-hint">{hint}</div> : null}
    </div>
  );
}
