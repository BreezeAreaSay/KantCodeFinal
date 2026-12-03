// Общие элементы интерфейса. Экраны собираются из них; новые общие элементы добавлять сюда не нужно —
// если чего-то не хватает, делайте внутри своей папки.
import { useEffect, useRef, type ButtonHTMLAttributes, type InputHTMLAttributes, type ReactNode, type SelectHTMLAttributes, type TextareaHTMLAttributes } from "react";
import type { Reason, Severity } from "../api/types";
import { fmtDaysLeft } from "../lib/format";
import "./ui.css";

type Tone = "neutral" | "critical" | "serious" | "warning" | "good" | "info" | "outline";

export function Button({ variant = "secondary", size, className = "", ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: "primary" | "secondary" | "ghost" | "danger"; size?: "small" }) {
  const cls = ["btn", variant !== "secondary" ? `btn--${variant}` : "", size ? `btn--${size}` : "", className].filter(Boolean).join(" ");
  return <button type="button" className={cls} {...rest} />;
}

export function Badge({ tone = "neutral", children, title }: { tone?: Tone; children: ReactNode; title?: string }) {
  return <span className={`badge${tone !== "neutral" ? ` badge--${tone}` : ""}`} title={title}>{children}</span>;
}

const SEVERITY_TONE: Record<Severity, Tone> = { 3: "critical", 2: "serious", 1: "warning", 0: "neutral" };
const SEVERITY_MARK: Record<Severity, string> = { 3: "▲", 2: "◆", 1: "●", 0: "○" };

/** Тяжесть проблемы: цвет всегда вместе со значком и подписью. */
export function SeverityBadge({ severity, label }: { severity: Severity; label: string }) {
  return <Badge tone={SEVERITY_TONE[severity]}><span aria-hidden="true">{SEVERITY_MARK[severity]}</span>{label}</Badge>;
}

/** Срок ответа заявителю: «осталось 2 дня», «срок вышел 3 дня назад». */
export function DaysLeft({ days }: { days: number }) {
  const tone: Tone = days < 0 ? "critical" : days <= 3 ? "serious" : days <= 7 ? "warning" : "neutral";
  return <Badge tone={tone}>{fmtDaysLeft(days)}</Badge>;
}

/** Пометка выдуманных данных: предписания в прототипе не настоящие. */
export function DemoTag() {
  return <Badge tone="outline" title="Демонстрационные данные: настоящих предписаний в прототипе нет">демо</Badge>;
}

/** Причины приоритета. limit — сколько показать (в строке очереди хватает двух-трёх). */
export function ReasonList({ reasons, limit }: { reasons: Reason[]; limit?: number }) {
  const shown = limit ? reasons.slice(0, limit) : reasons;
  return (
    <ul className="reasons">
      {shown.map((r, i) => (
        <li key={i}><span className="points">{r.points > 0 ? `+${r.points}` : r.points}</span><span>{r.text}</span></li>
      ))}
    </ul>
  );
}

export function Card({ children, className = "", flat }: { children: ReactNode; className?: string; flat?: boolean }) {
  return <div className={`card${flat ? " card--flat" : ""} ${className}`.trim()}>{children}</div>;
}

export function Section({ title, action, children }: { title: ReactNode; action?: ReactNode; children: ReactNode }) {
  return (
    <section className="section">
      <div className="section__head"><h3 className="section__title">{title}</h3>{action}</div>
      {children}
    </section>
  );
}

export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="field">
      <span className="field__label">{label}</span>
      {children}
      {hint ? <span className="field__hint">{hint}</span> : null}
    </label>
  );
}
export const Input = (p: InputHTMLAttributes<HTMLInputElement>) => <input {...p} className={`input ${p.className ?? ""}`.trim()} />;
export const Select = (p: SelectHTMLAttributes<HTMLSelectElement>) => <select {...p} className={`select ${p.className ?? ""}`.trim()} />;
export const Textarea = (p: TextareaHTMLAttributes<HTMLTextAreaElement>) => <textarea {...p} className={`textarea ${p.className ?? ""}`.trim()} />;

/** Переключатель из нескольких вариантов. */
export function Segmented<T extends string | number>({ value, onChange, options, label }: { value: T; onChange: (v: T) => void; options: { value: T; label: string }[]; label: string }) {
  return (
    <div className="segmented" role="group" aria-label={label}>
      {options.map((o) => (
        <button key={String(o.value)} type="button" aria-pressed={o.value === value} onClick={() => onChange(o.value)}>{o.label}</button>
      ))}
    </div>
  );
}

/** Окно поверх страницы. Закрывается кнопкой, клавишей Esc и щелчком по затемнению. */
export function Modal({ open, onClose, title, children, footer, wide }: { open: boolean; onClose: () => void; title: string; children: ReactNode; footer?: ReactNode; wide?: boolean }) {
  const ref = useRef<HTMLDialogElement>(null);
  const pressedOutside = useRef(false);
  useEffect(() => {
    const d = ref.current;
    if (!d) return;
    if (open && !d.open) d.showModal();
    if (!open && d.open) d.close();
  }, [open]);
  return (
    <dialog
      ref={ref}
      className={`modal${wide ? " modal--wide" : ""}`}
      onClose={onClose}
      // закрываем по щелчку мимо окна, но не когда выделение текста мышью закончилось за его краем
      onMouseDown={(e) => { pressedOutside.current = e.target === ref.current; }}
      onClick={(e) => { if (e.target === ref.current && pressedOutside.current) onClose(); }}
    >
      {open ? (
        <>
          <div className="modal__head"><h3>{title}</h3><Button variant="ghost" onClick={onClose} aria-label="Закрыть">Закрыть</Button></div>
          <div className="modal__body">{children}</div>
          {footer ? <div className="modal__foot">{footer}</div> : null}
        </>
      ) : null}
    </dialog>
  );
}

export function Notice({ tone = "info", children }: { tone?: "info" | "warning" | "critical"; children: ReactNode }) {
  return <div className={`notice${tone !== "info" ? ` notice--${tone}` : ""}`} role={tone === "critical" ? "alert" : undefined}>{children}</div>;
}

export const Loading = ({ text = "Загрузка…" }: { text?: string }) => <div className="state" role="status">{text}</div>;
export const ErrorBox = ({ error }: { error: unknown }) => <div className="state state--error" role="alert">{error instanceof Error ? error.message : "Не удалось загрузить данные"}</div>;
export const Empty = ({ children }: { children: ReactNode }) => <div className="state">{children}</div>;
