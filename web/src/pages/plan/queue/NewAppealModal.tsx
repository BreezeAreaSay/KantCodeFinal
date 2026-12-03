// Окно «Новое обращение»: текст и адрес, затем результат — тип проблемы, тяжесть, приоритет и его причины.
import { useEffect, useRef, useState } from "react";
import { ApiError } from "../../../api/client";
import { useCreateAppeal, useMeta, useQueue } from "../../../api/hooks";
import type { AppealDetail, HouseSearchItem, NewAppealBody } from "../../../api/types";
import { fmtNumber } from "../../../lib/format";
import { useInspector } from "../../../state/inspector";
import { Button, Field, Modal, Notice, ReasonList, SeverityBadge, Textarea } from "../../../ui";
import { AddressField } from "./AddressField";
import "./new-appeal.css";

/** Больше строк за один запрос сервер не отдаёт. */
const PLACE_LIMIT = 200;

/** Как сервер называет найденные персональные данные и как это показать человеку. */
const PERSONAL_DATA: Record<string, string> = {
  "телефон": "Номера телефонов",
  "почта": "Адреса электронной почты",
  "документ": "Номера документов и лицевых счетов",
  "фио": "Фамилии, имена, отчества",
  "маркер": "Пометки «скрыто» на месте уже убранных данных",
};

function errorText(error: unknown): string {
  const reason = error instanceof ApiError ? error.message.replace(/[.\s]+$/, "") : "Нет связи с сервером";
  return `Не удалось добавить обращение. ${reason}. Текст и адрес сохранены, можно попробовать ещё раз.`;
}

/** Какое место новое обращение заняло в очереди того, кому оно назначено. */
function QueuePlace({ appeal }: { appeal: AppealDetail }) {
  const { inspectorId } = useInspector();
  const mine = useQueue({ assignee: appeal.assignee ?? inspectorId, limit: PLACE_LIMIT });
  let place = "считаем…";
  if (mine.isError) place = "не удалось посчитать";
  else if (mine.data && !mine.isFetching) {
    const index = mine.data.items.findIndex((item) => item.id === appeal.id);
    place = index >= 0 ? `${index + 1} из ${fmtNumber(mine.data.total)}` : `дальше ${PLACE_LIMIT}-го из ${fmtNumber(mine.data.total)}`;
  }
  return (
    <>
      <dt>Место в вашей очереди</dt>
      <dd className="num">{place}</dd>
    </>
  );
}

function Result({ appeal }: { appeal: AppealDetail }) {
  const meta = useMeta();
  const state = appeal.state;
  const severity = state?.severity ?? appeal.problem.severity;
  const severityLabel = state?.severity_label ?? meta.data?.severity_labels[String(severity)] ?? "";
  const found = Object.entries(appeal.personal_data_found ?? {}).filter(([, n]) => n > 0);
  return (
    <div className="queue__result">
      <div>
        <div className="queue__result-head">
          <h4 className="queue__result-title">{appeal.problem.label}</h4>
          <SeverityBadge severity={severity} label={severityLabel} />
        </div>
        {appeal.address ? <p className="secondary">{appeal.address}</p> : null}
      </div>
      {state ? (
        <>
          <dl className="kv">
            <dt>Балл приоритета</dt>
            <dd className="num">{state.score}</dd>
            <QueuePlace appeal={appeal} />
          </dl>
          <div className="queue__result-reasons">
            <h4 className="queue__result-subtitle">Почему такой приоритет</h4>
            <ReasonList reasons={state.reasons} />
          </div>
        </>
      ) : (
        <Notice tone="warning">Приоритет ещё не посчитан. Откройте обращение чуть позже.</Notice>
      )}
      {found.length > 0 ? (
        <Notice>
          <p>В тексте найдены персональные данные:</p>
          <ul className="queue__result-found">
            {found.map(([key, n]) => (
              <li key={key}>
                {PERSONAL_DATA[key] ?? key}: <span className="num">{n}</span>
              </li>
            ))}
          </ul>
          <p>В письмо управляющей компании они не попадут.</p>
        </Notice>
      ) : null}
      {appeal.problem.determined_by === "правила" ? (
        <p className="queue__result-note">Тип проблемы определён по правилам. Когда текст будет разобран подробнее, тип и приоритет могут уточниться.</p>
      ) : null}
    </div>
  );
}

export function NewAppealModal({ open, onClose, onSelect }: { open: boolean; onClose: () => void; onSelect: (id: number) => void }) {
  const { inspectorId } = useInspector();
  const create = useCreateAppeal();
  // Набранное живёт здесь, а не внутри окна: случайно закрытое окно открывается с тем же текстом.
  const [text, setText] = useState("");
  const [address, setAddress] = useState("");
  const [house, setHouse] = useState<HouseSearchItem | null>(null);
  const formRef = useRef<HTMLDivElement>(null);
  const result = create.data;

  // Окно открылось на форме — курсор сразу в поле текста.
  useEffect(() => {
    if (open && !result) formRef.current?.querySelector("textarea")?.focus();
  }, [open, result]);

  const reset = () => {
    setText("");
    setAddress("");
    setHouse(null);
    create.reset();
  };
  const close = () => {
    if (result) reset();
    onClose();
  };
  const submit = () => {
    const body: NewAppealBody = { text: text.trim(), assignee: inspectorId };
    if (house) {
      body.house_id = house.id;
      body.address = house.address;
      body.municipality = house.municipality;
    } else if (address.trim()) {
      body.address = address.trim();
    }
    create.mutate(body);
  };
  const openAppeal = () => {
    if (!result) return;
    onSelect(result.id);
    close();
  };

  if (result) {
    return (
      <Modal
        open={open}
        onClose={close}
        title="Обращение добавлено в очередь"
        footer={
          <>
            <Button onClick={reset}>Добавить ещё одно</Button>
            <Button variant="primary" onClick={openAppeal}>
              Открыть обращение
            </Button>
          </>
        }
      >
        <Result appeal={result} />
      </Modal>
    );
  }

  return (
    <Modal
      open={open}
      onClose={close}
      title="Новое обращение"
      footer={
        <Button variant="primary" disabled={!text.trim() || create.isPending} onClick={submit}>
          {create.isPending ? "Добавляем…" : "Добавить в очередь"}
        </Button>
      }
    >
      <div className="queue__new" ref={formRef}>
        <Field label="Текст обращения" hint="Как написал или продиктовал заявитель. Телефоны и фамилии убирать не нужно: в письмо управляющей компании они не попадут.">
          <Textarea rows={7} required value={text} disabled={create.isPending} onChange={(e) => setText(e.target.value)} />
        </Field>
        <AddressField
          value={address}
          house={house}
          disabled={create.isPending}
          onChange={(value, picked) => {
            setAddress(value);
            setHouse(picked);
          }}
        />
        {create.isError ? <Notice tone="critical">{errorText(create.error)}</Notice> : null}
      </div>
    </Modal>
  );
}
