// Очередь обращений: счётчики, фильтры, список по приоритету и окно нового обращения.
import { useEffect, useRef, useState } from "react";
import { useMeta, useQueue } from "../../../api/hooks";
import type { Meta, QueueFilters, Severity, UkStatus } from "../../../api/types";
import { fmtNumber } from "../../../lib/format";
import { useInspector } from "../../../state/inspector";
import { Button, Empty, ErrorBox, Loading, Notice, Segmented, Select } from "../../../ui";
import { NewAppealModal } from "./NewAppealModal";
import { QueueRow } from "./QueueRow";
import "./queue.css";

/** Сколько строк добавляет «Показать ещё». */
const STEP = 50;
/** Больше 200 строк за один запрос сервер не отдаёт: всё, что дальше, догружается отдельными запросами со сдвигом. */
const SERVER_MAX = 200;
const SEVERITIES: Severity[] = [3, 2, 1, 0];
const UK_STATUSES: UkStatus[] = ["нет запроса", "письмо направлено", "ждём ответ", "ответа нет, срок вышел", "устранено", "не устранено"];

type Scope = "mine" | "all";
type RowProps = { selectedId: number | null; onSelect: (id: number) => void };

const capitalize = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** Счётчики по очереди специалиста или по всей очереди; фильтры тяжести и статуса на них не влияют. */
function Counters({ counts, mine }: { counts: Meta["counts"] | undefined; mine: boolean }) {
  const items: { n: number | undefined; label: string; title: string; alarm?: boolean }[] = [
    mine
      ? { n: counts?.open, label: "открыто у вас", title: "Ваши открытые обращения" }
      : { n: counts?.open, label: "всего открыто", title: "Открытые обращения у всех специалистов" },
    { n: counts?.urgent, label: "срочных", title: "Авария, угроза жизни или нет услуги" },
    { n: counts?.reply_soon, label: "срок ответа в ближайшие 5 дней", title: "Срок ответа заявителю истекает в ближайшие 5 дней" },
    { n: counts?.reply_overdue, label: "срок ответа вышел", title: "Срок ответа заявителю уже вышел", alarm: true },
    { n: counts?.uk_overdue, label: "УК не ответила в срок", title: "Управляющая компания не ответила на запрос в срок", alarm: true },
  ];
  return (
    <ul className="queue__counts" aria-label={mine ? "Ваша очередь" : "Вся очередь"}>
      {items.map((it) => (
        <li key={it.label} className={`queue__count${it.alarm && it.n ? " queue__count--alarm" : ""}`} title={it.title}>
          <b className="num">{fmtNumber(it.n)}</b>
          {it.label}
        </li>
      ))}
    </ul>
  );
}

/** Строки дальше двухсотой: отдельный запрос со сдвигом, строки встают в тот же список. */
function QueueTail({ filters, offset, limit, selectedId, onSelect }: RowProps & { filters: QueueFilters; offset: number; limit: number }) {
  const part = useQueue({ ...filters, limit, offset });
  if (!part.data) {
    return <li>{part.isError ? <ErrorBox error={part.error} /> : <Loading text="Загружаем ещё…" />}</li>;
  }
  return (
    <>
      {part.data.items.map((item) => (
        <QueueRow key={item.id} item={item} selected={item.id === selectedId} onSelect={onSelect} />
      ))}
    </>
  );
}

export function QueuePanel({ selectedId, onSelect }: { selectedId: number | null; onSelect: (id: number, opts?: { replace?: boolean }) => void }) {
  const { inspectorId } = useInspector();
  const meta = useMeta();
  const [scope, setScope] = useState<Scope>("mine");
  const [severity, setSeverity] = useState<Severity | "">("");
  const [ukStatus, setUkStatus] = useState<UkStatus | "">("");
  const [shown, setShown] = useState(STEP);
  const [creating, setCreating] = useState(false);

  const filters: QueueFilters = {};
  if (scope === "mine") filters.assignee = inspectorId;
  if (severity !== "") filters.severity = severity;
  if (ukStatus !== "") filters.uk_status = ukStatus;
  const narrowed = severity !== "" || ukStatus !== "";

  const head = useQueue({ ...filters, limit: Math.min(shown, SERVER_MAX) });
  const data = head.data;
  const total = data?.total ?? 0;
  const tails: { offset: number; limit: number }[] = [];
  for (let offset = SERVER_MAX; offset < Math.min(shown, total); offset += SERVER_MAX) {
    tails.push({ offset, limit: Math.min(SERVER_MAX, shown - offset) });
  }
  const visible = Math.min(total, (data?.items.length ?? 0) + tails.reduce((sum, t) => sum + t.limit, 0));

  // Список загрузился, а обращение не выбрано — открываем первое, самое срочное. Один раз за заход на страницу.
  const autoSelected = useRef(false);
  const firstId = head.isPlaceholderData ? undefined : data?.items[0]?.id;
  useEffect(() => {
    if (autoSelected.current || selectedId != null || firstId == null) return;
    autoSelected.current = true;
    onSelect(firstId, { replace: true }); // автовыбор не должен оставлять в истории пустой шаг «/plan»
  }, [selectedId, firstId, onSelect]);

  // Обращение выбрали не щелчком по строке (только что добавили, открыли по ссылке) — один раз показываем, где оно в очереди.
  const rootRef = useRef<HTMLDivElement>(null);
  const pickedInList = useRef<number | null>(null);
  const seenSelected = useRef<number | null>(null);
  const toReveal = useRef<number | null>(null);
  useEffect(() => {
    if (seenSelected.current !== selectedId) {
      seenSelected.current = selectedId;
      toReveal.current = selectedId === pickedInList.current ? null : selectedId;
      pickedInList.current = null;
    }
    if (toReveal.current == null) return;
    const row = rootRef.current?.querySelector(`[data-appeal="${toReveal.current}"]`);
    if (!row) return;
    row.scrollIntoView({ block: "center" });
    toReveal.current = null;
  });
  const pickInList = (id: number) => {
    pickedInList.current = id;
    onSelect(id);
  };

  // Смена фильтра начинает список заново: первые строки, колонка прокручена к началу.
  const restart = () => {
    setShown(STEP);
    toReveal.current = null;
    rootRef.current?.scrollIntoView({ block: "start" });
  };
  const showMore = () => {
    setShown((n) => n + STEP);
    toReveal.current = null;
  };
  const resetFilters = () => {
    setSeverity("");
    setUkStatus("");
    restart();
  };

  const severityLabels = meta.data?.severity_labels;

  let list;
  if (!data || (head.isPlaceholderData && data.items.length === 0)) {
    list = head.isError ? <ErrorBox error={head.error} /> : <Loading text="Загружаем очередь…" />;
  } else if (data.items.length === 0) {
    list = (
      <Empty>
        <div className="queue__empty">
          {narrowed ? "По выбранным условиям обращений нет" : scope === "mine" ? "У вас нет открытых обращений" : "Открытых обращений нет"}
          {narrowed ? <Button size="small" onClick={resetFilters}>Сбросить условия</Button> : null}
        </div>
      </Empty>
    );
  } else {
    list = (
      <>
        {head.isError ? (
          <div className="queue__notice">
            <Notice tone="warning">Не удалось обновить очередь. Показаны данные, загруженные раньше.</Notice>
          </div>
        ) : null}
        <ul className="queue__list" aria-label="Обращения по приоритету" aria-busy={head.isPlaceholderData}>
          {data.items.map((item) => (
            <QueueRow key={item.id} item={item} selected={item.id === selectedId} onSelect={pickInList} />
          ))}
          {tails.map((t) => (
            <QueueTail key={t.offset} filters={filters} offset={t.offset} limit={t.limit} selectedId={selectedId} onSelect={pickInList} />
          ))}
        </ul>
        <div className="queue__more">
          <span role="status">
            Показано {fmtNumber(visible)} из {fmtNumber(total)}
          </span>
          {visible < total ? (
            <Button size="small" disabled={head.isPlaceholderData} onClick={showMore}>
              Показать ещё
            </Button>
          ) : null}
        </div>
      </>
    );
  }

  return (
    <div className="queue" ref={rootRef}>
      <div className="queue__head">
        <Counters counts={scope === "mine" ? data?.counts : meta.data?.counts} mine={scope === "mine"} />
        <div className="spread">
          <Segmented<Scope>
            label="Чьи обращения показывать"
            value={scope}
            onChange={(v) => {
              setScope(v);
              restart();
            }}
            options={[
              { value: "mine", label: "Мои" },
              { value: "all", label: "Все" },
            ]}
          />
          <Button variant="primary" onClick={() => setCreating(true)}>
            Новое обращение
          </Button>
        </div>
        <div className="queue__filters">
          <Select
            aria-label="Тяжесть"
            value={severity === "" ? "" : String(severity)}
            onChange={(e) => {
              setSeverity(e.target.value === "" ? "" : (Number(e.target.value) as Severity));
              restart();
            }}
          >
            <option value="">Тяжесть: любая</option>
            {SEVERITIES.map((s) => (
              <option key={s} value={s}>
                {severityLabels?.[String(s)] ? capitalize(severityLabels[String(s)]) : `Тяжесть ${s}`}
              </option>
            ))}
          </Select>
          <Select
            aria-label="Статус по управляющей компании"
            value={ukStatus}
            onChange={(e) => {
              setUkStatus(e.target.value as UkStatus | "");
              restart();
            }}
          >
            <option value="">УК: любой статус</option>
            {UK_STATUSES.map((s) => (
              <option key={s} value={s}>
                УК: {s}
              </option>
            ))}
          </Select>
        </div>
      </div>
      {list}
      <NewAppealModal open={creating} onClose={() => setCreating(false)} onSelect={onSelect} />
    </div>
  );
}
