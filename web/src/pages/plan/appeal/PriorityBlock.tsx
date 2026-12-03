// «Почему такой приоритет»: балл с причинами и нормативный срок устранения.
import type { AppealDetail } from "../../../api/types";
import { plural } from "../../../lib/format";
import { Badge, Button, Card, DemoTag, ReasonList, Section } from "../../../ui";
import { hasDemoPrescription } from "./labels";

const DETERMINED_BY: Record<string, string> = {
  "правила": "правилами — по словам и теме обращения",
  "модель": "языковой моделью",
  "инспектор": "инспектором вручную",
};

function determinedBy(value: string | null): string {
  if (!value) return "Кем определён тип проблемы, неизвестно";
  return `Тип проблемы определён ${DETERMINED_BY[value] ?? `так: ${value}`}`;
}

export function PriorityBlock({ appeal, onFixProblem }: { appeal: AppealDetail; onFixProblem?: () => void }) {
  const s = appeal.state;
  const p = appeal.problem;
  const aboutPrescription = s?.reasons.some((r) => r.code === "prescription") && hasDemoPrescription(appeal);
  return (
    <Card>
      <Section title="Почему такой приоритет">
        <div className="appeal__priority">
          <div className="appeal__priority-score">
            {s ? (
              <>
                <div className="appeal__score">
                  <span className="appeal__score-value num">{s.score}</span>
                  <span className="secondary">{plural(s.score, "балл", "балла", "баллов")} — сумма причин ниже</span>
                </div>
                <ReasonList reasons={s.reasons} />
                {aboutPrescription ? <div className="appeal__small row"><DemoTag /><span>предписание в причинах — из демонстрационных данных</span></div> : null}
              </>
            ) : (
              <p className="secondary">Приоритет не рассчитан: обращение не стоит в очереди.</p>
            )}
          </div>

          <div className="appeal__norm">
            <div className="appeal__subtitle row">
              <span>Нормативный срок устранения</span>
              {p.norm_text && !p.norm_verified ? <Badge tone="warning">рабочий срок</Badge> : null}
            </div>
            {p.norm_text ? (
              <>
                <p>{p.norm_text}</p>
                {p.norm_source ? <p className="appeal__small">Источник: {p.norm_source}</p> : null}
                {p.norm_verified ? null : <p className="appeal__small">Срок рабочий: в документе он прямо не назван, перед ссылкой на него нужно свериться с текстом.</p>}
              </>
            ) : (
              <p className="secondary">Для этого типа проблемы нормативный срок не задан.</p>
            )}
            <div className="appeal__small row">
              <span>{determinedBy(p.determined_by)}</span>
              {onFixProblem ? <Button variant="ghost" size="small" onClick={onFixProblem}>Исправить</Button> : null}
            </div>
          </div>
        </div>
      </Section>
    </Card>
  );
}
