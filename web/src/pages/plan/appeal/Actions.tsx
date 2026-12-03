// Ряд действий. Верхняя строка — шаги пути инспектора, следующий по порядку шаг выделен.
// Нижняя строка — служебные действия.
import type { AppealDetail } from "../../../api/types";
import { Button } from "../../../ui";
import { nextStep, type DraftRequest, type SmallAction, type Step } from "./labels";

export function Actions({ appeal, onDraft, onAction }: { appeal: AppealDetail; onDraft: (r: DraftRequest) => void; onAction: (a: SmallAction) => void }) {
  const next = nextStep(appeal);
  const variant = (step: Step) => (step === next ? "primary" : "secondary");
  return (
    <div className="appeal__actions">
      <div className="appeal__actions-row" role="group" aria-label="Работа по обращению">
        <Button variant={variant("uk_request")} onClick={() => onDraft({ kind: "uk_request" })}>Запрос в УК</Button>
        <Button onClick={() => onDraft({ kind: "info_letter" })}>Информационное письмо</Button>
        <Button variant={variant("uk_answered")} onClick={() => onAction("uk_answered")}>Отметить ответ УК</Button>
        <Button variant={variant("knm_planned")} onClick={() => onAction("knm_planned")}>Назначить проверку</Button>
        <Button variant={variant("citizen_answer")} onClick={() => onDraft({ kind: "citizen_answer" })}>Ответ заявителю</Button>
        <Button variant={variant("closed")} onClick={() => onAction("closed")}>Закрыть обращение</Button>
      </div>
      <div className="appeal__actions-row" role="group" aria-label="Служебные действия">
        <Button size="small" onClick={() => onAction("priority_adjusted")}>Изменить приоритет</Button>
        <Button size="small" onClick={() => onAction("problem_changed")}>Исправить тип проблемы</Button>
        <Button size="small" onClick={() => onAction("assigned")}>Передать</Button>
      </div>
    </div>
  );
}
