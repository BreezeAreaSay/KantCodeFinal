// Подсказки помощника. Если у подсказки есть готовое письмо, рядом кнопка, которая его открывает.
import type { AppealDetail, DraftKind } from "../../../api/types";
import { Button, DemoTag, Notice } from "../../../ui";
import { hasDemoPrescription, type DraftRequest } from "./labels";

const SUGGEST_BUTTON: Record<DraftKind, string> = {
  uk_request: "Подготовить запрос в УК",
  info_letter: "Подготовить информационное письмо",
  citizen_answer: "Подготовить ответ заявителю",
};

export function Hints({ appeal, onDraft }: { appeal: AppealDetail; onDraft: (r: DraftRequest) => void }) {
  if (appeal.hints.length === 0) return null;
  const demo = hasDemoPrescription(appeal);
  return (
    <div className="appeal__hints">
      {appeal.hints.map((h) => {
        const suggest = h.suggest;
        return (
          <Notice key={h.code} tone={h.code === "no_uk" || h.code === "norm_unverified" ? "warning" : "info"}>
            <div className="appeal__hint">
              <span>{h.text}{h.code === "prescription_same" && demo ? <> <DemoTag /></> : null}</span>
              {suggest ? (
                <Button size="small" onClick={() => onDraft({ kind: suggest.draft, citizenKind: suggest.citizen_kind })}>{SUGGEST_BUTTON[suggest.draft] ?? "Подготовить письмо"}</Button>
              ) : null}
            </div>
          </Notice>
        );
      })}
    </div>
  );
}
