// Пометки, общие для карточек компании и дома: уровень рейтинга и статус предписания.
import type { ComponentProps } from "react";
import { fmtNumber } from "../../lib/format";
import { Badge } from "../../ui";

type Tone = ComponentProps<typeof Badge>["tone"];

/** Пороги взяты из самого мониторинга: до 40 включительно — низкий, 41–74 — средний, от 75 — высокий. */
export function ratingLevel(score: number): { word: string; tone: Tone } {
  if (score <= 40) return { word: "низкий", tone: "critical" };
  if (score < 75) return { word: "средний", tone: "warning" };
  return { word: "высокий", tone: "good" };
}

/** Рейтинг числом и словом; если рейтинга нет — прочерк. */
export function RatingBadge({ score }: { score: number | null | undefined }) {
  if (score == null) return <span className="muted" title="Рейтинга нет">—</span>;
  const { word, tone } = ratingLevel(score);
  return <Badge tone={tone} title={`Рейтинг ${fmtNumber(score)} из 100`}>{`${fmtNumber(score)} · ${word}`}</Badge>;
}

const PRESCRIPTION_TONE: Record<string, Tone> = {
  "действует": "info",
  "срок истёк, проверка не проведена": "serious",
  "исполнено": "good",
  "не исполнено": "critical",
};

export function PrescriptionStatus({ status }: { status: string }) {
  return <Badge tone={PRESCRIPTION_TONE[status] ?? "neutral"}>{status}</Badge>;
}
