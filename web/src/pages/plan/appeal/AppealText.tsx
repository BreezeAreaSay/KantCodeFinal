// Текст обращения целиком и ответ ведомства, если он уже был.
import type { AppealDetail } from "../../../api/types";
import { Card, Section } from "../../../ui";

export function AppealText({ appeal }: { appeal: AppealDetail }) {
  return (
    <Card>
      <Section title="Текст обращения">
        {appeal.applicant || appeal.apartment ? (
          <ul className="appeal__meta">
            {appeal.applicant ? <li><span className="muted">Заявитель</span> {appeal.applicant}</li> : null}
            {appeal.apartment ? <li><span className="muted">Квартира</span> {appeal.apartment}</li> : null}
          </ul>
        ) : null}
        {appeal.description.trim() ? <div className="appeal__text">{appeal.description}</div> : <p className="secondary">Текста в обращении нет.</p>}
        {appeal.answer ? (
          <div className="appeal__answer">
            <div className="appeal__subtitle">Ответ ведомства</div>
            <div className="appeal__text">{appeal.answer}</div>
          </div>
        ) : null}
      </Section>
    </Card>
  );
}
