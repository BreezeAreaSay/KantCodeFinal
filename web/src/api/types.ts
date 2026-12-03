// Типы ответов сервера. Источник истины — api/main.py; описание запросов — docs/api.md.

export type Severity = 0 | 1 | 2 | 3;
export type UkStatus = "нет запроса" | "письмо направлено" | "ждём ответ" | "ответа нет, срок вышел" | "устранено" | "не устранено";
export type CitizenStatus = "нет ответа" | "промежуточный ответ" | "итоговый ответ";

export interface Reason { code: string; text: string; points: number }
export interface UkRef { inn: string; name: string }

export interface QueueItem {
  id: number;
  received: string;
  source: string;
  address: string | null;
  house_id: number | null;
  territory: string | null;
  topic: string | null;
  text: string;
  problem: { code: string; label: string };
  score: number;
  severity: Severity;
  severity_label: string;
  days_left: number;
  reply_due: string;
  reasons: Reason[];
  uk_status: UkStatus;
  citizen_status: CitizenStatus;
  uk_due: string | null;
  knm_date: string | null;
  assignee: number | null;
  uk: UkRef | null;
}
/** counts — счётчики по тому же специалисту, что и список (без фильтров тяжести и статуса). */
export interface QueueResponse { total: number; counts: Meta["counts"]; items: QueueItem[] }
export interface QueueFilters {
  assignee?: number;
  territory?: string;
  severity?: Severity;
  uk_status?: UkStatus;
  citizen_status?: CitizenStatus;
  limit?: number;
  offset?: number;
}

export interface Inspector { id: number; name: string }
export interface ProblemType { code: string; label: string; severity: Severity; norm_days: number | null; norm_verified: boolean }
export interface Meta {
  today: string;
  counts: { open: number; reply_overdue: number; reply_soon: number; urgent: number; uk_overdue: number };
  inspectors: Inspector[];
  severity_labels: Record<string, string>;
  problem_types: ProblemType[];
  event_types: Record<string, string>;
  citizen_answer_kinds: Record<string, string>;
  map: { yandex_key: string | null; start: { lat: number | null; lon: number | null } };
}

export interface Prescription {
  id: string;
  violation_type: string;
  requirement: string;
  issued_date: string;
  deadline_date: string;
  check_date: string | null;
  status: string;
  is_demo: boolean;
}
export interface ManagementRecord {
  uk_inn: string | null;
  uk_name: string | null;
  start_date: string | null;
  end_date: string | null;
  excluded_date: string | null;
  exclusion_basis: string | null;
}
export interface HouseUk {
  inn: string;
  name: string;
  email: string | null;
  phone: string | null;
  rating_score: number | null;
  rating_rank: number | null;
  source: string | null;
}
export interface HouseSummary {
  id: number;
  address: string;
  territory: string | null;
  year_built: number | null;
  lat: number | null;
  lon: number | null;
  /** Адрес дома в реестре лицензий, если дом там найден. */
  registry_address: string | null;
  /** Как этот же дом пишут в обращениях: дом «137-143» встречается как «д. 143», «д. 137» и т. д. */
  aliases: string[];
  uk: HouseUk | null;
  /** Откуда взята УК и насколько надёжно найден дом в реестре */
  uk_note: string | null;
  management_history: ManagementRecord[];
  stats: {
    appeals_90d: number;
    applicants_90d: number;
    appeals_total: number;
    first_appeal: string | null;
    topics_90d: { topic: string; n: number }[];
  };
  active_prescriptions: Prescription[];
}
export interface TimelineItem {
  date: string | null;
  kind: "обращение" | "действие" | "дело" | "предписание";
  title: string | null;
  text: string;
  appeal_id?: number | null;
  answer?: string | null;
  open?: boolean;
  demo?: boolean;
}
export interface MonthCount { month: string; n: number }
export interface HouseDetail extends HouseSummary {
  /** Два года по месяцам, включая месяцы без обращений. */
  monthly: MonthCount[];
  open_appeals: QueueItem[];
  timeline: TimelineItem[];
  /** Сколько записей в ленте всего; в timeline приходят последние 60. */
  timeline_total: number;
}
export interface HouseSearchItem { id: number; address: string; territory: string | null; municipality: string; uk_name: string | null }

export interface AppealEvent {
  id: number;
  type: EventType;
  title: string;
  payload: Record<string, unknown>;
  author: number | null;
  date: string;
  due_date: string | null;
}
export interface Hint { code: string; text: string; suggest?: { draft: DraftKind; citizen_kind?: CitizenAnswerKind } }
export interface AppealState {
  score: number;
  severity: Severity;
  severity_label: string;
  days_left: number;
  reply_due: string;
  reasons: Reason[];
  uk_status: UkStatus;
  citizen_status: CitizenStatus;
  uk_due: string | null;
  knm_date: string | null;
}
export interface AppealDetail {
  id: number;
  received: string;
  source: string;
  subject: string | null;
  topic: string | null;
  address: string | null;
  apartment: string | null;
  applicant: string | null;
  description: string;
  answer: string | null;
  is_open: boolean;
  assignee: number | null;
  problem: {
    code: string;
    label: string;
    severity: Severity;
    norm_days: number | null;
    norm_text: string;
    norm_verified: boolean;
    norm_source: string;
    apartment: boolean;
    matched_by: string;
    matched_fragment: string;
    /** кто определил тип: правила, модель или инспектор */
    determined_by: string | null;
    about: string | null;
  };
  state: AppealState | null;
  hints: Hint[];
  events: AppealEvent[];
  house: HouseSummary | null;
  house_timeline: TimelineItem[];
  /** только в ответе на создание обращения: что из персональных данных найдено в тексте */
  personal_data_found?: Record<string, number>;
}
export interface NewAppealBody {
  text: string;
  address?: string;
  house_id?: number;
  municipality?: string;
  applicant?: string;
  topic?: string;
  source?: string;
  assignee?: number;
}

export type DraftKind = "uk_request" | "info_letter" | "citizen_answer";
export type CitizenAnswerKind = "uk_letter_sent" | "knm_planned" | "prescription_active";
export interface DraftBody { kind: DraftKind; citizen_kind?: CitizenAnswerKind; uk_inn?: string }
/** Письмо в УК. Для ответа заявителю приходят только kind, title и body. */
export interface Draft {
  kind: string;
  body: string;
  title?: string;
  to_name?: string;
  to_email?: string;
  subject?: string;
  due_date?: string | null;
  apartment_included?: boolean;
  /** Что проверка нашла в тексте лишнего; пустой список — письмо чистое */
  check?: string[];
}

export type EventType =
  | "uk_request_sent" | "uk_letter_sent" | "uk_answered" | "citizen_answered" | "knm_planned"
  | "priority_adjusted" | "problem_changed" | "assigned" | "closed" | "reopened";
export interface NewEventBody { type: EventType; payload?: Record<string, unknown>; author?: number }

export interface CompanyBrief { inn: string; name: string; email: string | null; territory: string | null; houses_count: number | null; rating_score: number | null }
export interface CompanyDetail {
  inn: string;
  name: string;
  name_full: string | null;
  type: string | null;
  territory: string | null;
  legal_address: string | null;
  phone: string | null;
  email: string | null;
  site: string | null;
  houses_count: number | null;
  rating: { score: number; rank: number | null; of: number; source: string } | null;
  stats: { houses_with_appeals: number; appeals_365d: number; appeals_90d: number; open_now: number };
  cases: { n: number; fines: number; paid: number; not_fulfilled: number };
  prescriptions: { status: string; n: number }[];
  top_houses: { id: number; address: string; n: number; applicants: number }[];
  monthly: MonthCount[];
}

export interface DeadlineItem {
  date: string;
  kind: "ответ заявителю" | "ответ УК" | "контрольное мероприятие" | "срок предписания" | "проверка предписания";
  appeal_id?: number;
  prescription_id?: string;
  house_id?: number | null;
  address: string | null;
  /** кто ведёт: номер инспектора */
  assignee?: number | null;
  /** тип проблемы у обращения или вид нарушения у предписания */
  title?: string | null;
  demo?: boolean;
  overdue: boolean;
  days: number;
}
export interface DeadlinesResponse { today: string; until: string; total: number; overdue: number; items: DeadlineItem[] }

export interface VisitPoint {
  kind: "проверка предписания" | "контрольное мероприятие";
  title: string | null;
  prescription_id?: string;
  appeal_id?: number;
  house_id: number;
  address: string | null;
  lat: number | null;
  lon: number | null;
  demo?: boolean;
  /** Номер специалиста, чей это выезд. */
  inspector: number | null;
}
export interface VisitsResponse {
  day: string;
  ordered: boolean;
  km_straight: number | null;
  points: VisitPoint[];
  start: { lat: number; lon: number } | null;
  note: string | null;
}

export interface InspectorLoad { id: number; name: string; open: number; urgent: number; reply_soon: number; visits_7d: number; overloaded: boolean }
export interface LoadResponse { today: string; average_open: number; inspectors: InspectorLoad[] }
