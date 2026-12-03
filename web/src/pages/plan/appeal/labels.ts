// Общие подписи и мелкие помощники карточки обращения.
import type { AppealDetail, CitizenAnswerKind, CitizenStatus, DraftKind, Inspector, UkStatus } from "../../../api/types";

export type Tone = "neutral" | "critical" | "serious" | "warning" | "good" | "info";

export const UK_TONE: Record<UkStatus, Tone> = {
  "нет запроса": "neutral",
  "письмо направлено": "info",
  "ждём ответ": "info",
  "ответа нет, срок вышел": "critical",
  "устранено": "good",
  "не устранено": "serious",
};

export const CITIZEN_TONE: Record<CitizenStatus, Tone> = {
  "нет ответа": "neutral",
  "промежуточный ответ": "info",
  "итоговый ответ": "good",
};

/** Какое письмо открыть в окне письма. */
export interface DraftRequest { kind: DraftKind; citizenKind?: CitizenAnswerKind }

/** Небольшие действия: все живут в одном окне с разными полями. */
export type SmallAction = "uk_answered" | "knm_planned" | "priority_adjusted" | "problem_changed" | "assigned" | "closed";

export const DRAFT_TITLE: Record<DraftKind, string> = {
  uk_request: "Запрос в управляющую компанию",
  info_letter: "Информационное письмо в управляющую компанию",
  citizen_answer: "Ответ заявителю",
};

export function inspectorName(inspectors: Inspector[] | undefined, id: number | null | undefined): string {
  if (id == null) return "не назначено";
  return inspectors?.find((i) => i.id === id)?.name ?? `Инспектор ${id}`;
}

/** Можно ли работать с обращением: открыто и стоит в очереди. */
export function canAct(appeal: AppealDetail): boolean {
  return appeal.is_open && appeal.state != null;
}

/** Есть ли у дома действующее предписание из демонстрационных данных. */
export function hasDemoPrescription(appeal: AppealDetail): boolean {
  return appeal.house?.active_prescriptions.some((p) => p.is_demo) ?? false;
}

export type Step = "uk_request" | "uk_answered" | "knm_planned" | "citizen_answer" | "closed";

/**
 * Следующий шаг по пути инспектора: запрос в УК → ответ УК → ответ заявителю → закрытие.
 * Эта кнопка выделяется в ряду действий.
 */
export function nextStep(appeal: AppealDetail): Step {
  const s = appeal.state;
  if (!s) return "uk_request";
  if (s.uk_status === "ждём ответ" || s.uk_status === "ответа нет, срок вышел") return "uk_answered";
  if (s.citizen_status === "итоговый ответ") return "closed";
  if (s.uk_status === "нет запроса") return "uk_request";
  if (s.uk_status === "не устранено" && !s.knm_date) return "knm_planned";
  return "citizen_answer";
}
