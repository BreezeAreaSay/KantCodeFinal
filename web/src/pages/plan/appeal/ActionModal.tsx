// Одно небольшое окно для всех коротких действий: ответ УК, проверка, приоритет, тип проблемы, передача, закрытие.
// Окно живёт, пока открыто: родитель показывает его, когда действие выбрано, и убирает после закрытия.
import { useState } from "react";
import { useAddEvent, useMeta } from "../../../api/hooks";
import type { AppealDetail } from "../../../api/types";
import { useInspector } from "../../../state/inspector";
import { Button, Field, Input, Loading, Modal, Notice, Segmented, Select, Textarea } from "../../../ui";
import { inspectorName, type SmallAction } from "./labels";

const TITLE: Record<SmallAction, string> = {
  uk_answered: "Ответ управляющей компании",
  knm_planned: "Назначить проверку",
  priority_adjusted: "Изменить приоритет",
  problem_changed: "Исправить тип проблемы",
  assigned: "Передать обращение",
  closed: "Закрыть обращение",
};

const SUBMIT: Record<SmallAction, string> = {
  uk_answered: "Записать ответ",
  knm_planned: "Назначить проверку",
  priority_adjusted: "Изменить приоритет",
  problem_changed: "Сохранить тип проблемы",
  assigned: "Передать",
  closed: "Закрыть обращение",
};

const OTHER = "Другое";
const RESULTS = [
  "Управляющая компания устранила нарушение, проверка не понадобилась",
  "Нарушение устранено после проверки",
  "Нарушение не подтвердилось",
  "Заявителю дан ответ, других мер не требуется",
  "Обращение передано в другое ведомство",
  OTHER,
];

type Built = { payload: Record<string, unknown> } | { missing: string };

export function ActionModal({ appeal, action, onClose }: { appeal: AppealDetail; action: SmallAction; onClose: () => void }) {
  const meta = useMeta();
  const { inspectorId } = useInspector();
  const addEvent = useAddEvent(appeal.id);

  const [fixed, setFixed] = useState<"yes" | "no" | "">("");
  const [note, setNote] = useState("");
  const [date, setDate] = useState("");
  const [direction, setDirection] = useState<"up" | "down">("up");
  const [amount, setAmount] = useState(20);
  const [code, setCode] = useState("");
  const [inspector, setInspector] = useState("");
  const [result, setResult] = useState(appeal.state?.uk_status === "устранено" ? RESULTS[0] : "");
  const [confirmed, setConfirmed] = useState(false);

  const lists = meta.data;
  const today = lists?.today ?? "";
  const text = note.trim();

  function build(): Built {
    switch (action) {
      case "uk_answered":
        if (!fixed) return { missing: "Отметьте, устранено ли нарушение" };
        return { payload: { fixed: fixed === "yes", note: text } };
      case "knm_planned":
        if (!date) return { missing: "Укажите дату проверки" };
        if (today && date < today) return { missing: "Дата проверки не может быть раньше сегодняшней" };
        return { payload: text ? { date, note: text } : { date } };
      case "priority_adjusted":
        if (!text) return { missing: "Напишите причину" };
        return { payload: { delta: direction === "up" ? amount : -amount, note: text } };
      case "problem_changed":
        if (!code) return { missing: "Выберите тип проблемы" };
        if (code === appeal.problem.code) return { missing: "Этот тип уже стоит у обращения" };
        return { payload: { code } };
      case "assigned":
        if (!inspector) return { missing: "Выберите инспектора" };
        return { payload: text ? { inspector: Number(inspector), note: text } : { inspector: Number(inspector) } };
      case "closed":
        if (!result) return { missing: "Выберите, чем закончилось обращение" };
        if (result === OTHER && !text) return { missing: "Напишите, чем закончилось обращение" };
        if (!confirmed) return { missing: "Подтвердите закрытие" };
        if (result === OTHER) return { payload: { result: text } };
        return { payload: text ? { result, note: text } : { result } };
    }
  }

  const built = build();
  const submit = () => {
    if ("payload" in built) addEvent.mutate({ type: action, payload: built.payload, author: inspectorId }, { onSuccess: onClose });
  };

  const footer = (
    <>
      {"missing" in built ? <span className="appeal__foot-note">{built.missing}</span> : null}
      <Button onClick={onClose}>Отмена</Button>
      <Button variant="primary" disabled={"missing" in built || addEvent.isPending} onClick={submit}>{addEvent.isPending ? "Сохраняем…" : SUBMIT[action]}</Button>
    </>
  );

  const noteField = (label: string, hint?: string) => (
    <Field label={label} hint={hint}>
      <Textarea value={note} onChange={(e) => setNote(e.target.value)} rows={3} />
    </Field>
  );

  let fields;
  if (action === "uk_answered") {
    fields = (
      <>
        <div className="appeal__form-group">
          <span className="field__label">Что ответила управляющая компания</span>
          <Segmented
            label="Что ответила управляющая компания"
            value={fixed}
            onChange={setFixed}
            options={[{ value: "yes", label: "Нарушение устранено" }, { value: "no", label: "Не устранено" }]}
          />
        </div>
        {noteField("Примечание", "Например: что сделано, чем подтверждено — акт, фотографии")}
      </>
    );
  } else if (action === "knm_planned") {
    fields = (
      <>
        <Field label="Дата проверки" hint="Проверка появится в сроках и в выездах на этот день">
          <Input type="date" className="appeal__date" value={date} min={today || undefined} onChange={(e) => setDate(e.target.value)} />
        </Field>
        {noteField("Примечание")}
      </>
    );
  } else if (action === "priority_adjusted") {
    fields = (
      <>
        <div className="appeal__form-group">
          <span className="field__label">Что сделать с обращением в очереди</span>
          <div className="row">
            <Segmented label="Поднять или опустить" value={direction} onChange={setDirection} options={[{ value: "up", label: "Поднять" }, { value: "down", label: "Опустить" }]} />
            <Segmented label="На сколько баллов" value={amount} onChange={setAmount} options={[{ value: 10, label: "на 10" }, { value: 20, label: "на 20" }, { value: 40, label: "на 40" }]} />
          </div>
          {appeal.state ? <span className="field__hint">Сейчас у обращения {appeal.state.score}, станет {appeal.state.score + (direction === "up" ? amount : -amount)}</span> : null}
        </div>
        {noteField("Причина", "Причина попадёт в журнал действий")}
      </>
    );
  } else if (action === "problem_changed") {
    fields = !lists ? <Loading /> : (
      <Field label="Тип проблемы" hint="Приоритет пересчитается. Модель этот тип больше не изменит.">
        <Select value={code} onChange={(e) => setCode(e.target.value)}>
          <option value="">Выберите тип</option>
          {lists.problem_types.map((t) => {
            const severity = lists.severity_labels[String(t.severity)];
            return (
              <option key={t.code} value={t.code}>
                {t.label}{severity ? ` — ${severity}` : ""}{t.code === appeal.problem.code ? " (сейчас)" : ""}
              </option>
            );
          })}
        </Select>
      </Field>
    );
  } else if (action === "assigned") {
    fields = !lists ? <Loading /> : (
      <>
        <Field label="Кому передать" hint={`Сейчас: ${inspectorName(lists.inspectors, appeal.assignee)}`}>
          <Select value={inspector} onChange={(e) => setInspector(e.target.value)}>
            <option value="">Выберите инспектора</option>
            {lists.inspectors.filter((i) => i.id !== appeal.assignee).map((i) => <option key={i.id} value={i.id}>{i.name}</option>)}
          </Select>
        </Field>
        {noteField("Примечание")}
      </>
    );
  } else {
    fields = (
      <>
        <Field label="Чем закончилось">
          <Select value={result} onChange={(e) => setResult(e.target.value)}>
            <option value="">Выберите итог</option>
            {RESULTS.map((r) => <option key={r} value={r}>{r}</option>)}
          </Select>
        </Field>
        {noteField(result === OTHER ? "Чем закончилось обращение" : "Примечание")}
        {appeal.state && appeal.state.citizen_status !== "итоговый ответ" ? (
          <Notice tone="warning">Итоговый ответ заявителю по этому обращению ещё не отмечен.</Notice>
        ) : null}
        <label className="appeal__check">
          <input type="checkbox" checked={confirmed} onChange={(e) => setConfirmed(e.target.checked)} />
          <span>Подтверждаю: работа завершена, обращение уйдёт из очереди. Вернуть его в работу отсюда нельзя.</span>
        </label>
      </>
    );
  }

  return (
    <Modal open onClose={onClose} title={TITLE[action]} footer={footer}>
      {fields}
      {addEvent.isError ? <Notice tone="critical">Не удалось сохранить: {addEvent.error instanceof Error ? addEvent.error.message : "сервер не ответил"}</Notice> : null}
    </Modal>
  );
}
