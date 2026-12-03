// Окно письма: черновик запроса в УК, информационного письма или ответа заявителю.
// Письмо готовит сервер, инспектор читает его, правит и отмечает отправленным. Настоящей отправки почты в прототипе нет.
// Окно живёт, пока открыто: родитель показывает его, когда выбрано письмо, и убирает после закрытия.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useAddEvent, useDraft, useMeta } from "../../../api/hooks";
import type { AppealDetail, CitizenAnswerKind, CompanyBrief } from "../../../api/types";
import { fmtDate } from "../../../lib/format";
import { useInspector } from "../../../state/inspector";
import { Button, DemoTag, Field, Input, Loading, Modal, Notice, Textarea } from "../../../ui";
import { CompanyPicker } from "./CompanyPicker";
import { copyText, type CopyResult } from "./clipboard";
import { DRAFT_TITLE, hasDemoPrescription, type DraftRequest } from "./labels";
import { findPersonalData, type Finding } from "./personalData";

const CITIZEN_KINDS: Record<CitizenAnswerKind, string> = {
  uk_letter_sent: "В управляющую компанию направлено письмо",
  knm_planned: "Назначено контрольное мероприятие",
  prescription_active: "По дому действует предписание",
};

function defaultCitizenKind(appeal: AppealDetail): CitizenAnswerKind {
  if (appeal.state?.knm_date) return "knm_planned";
  if (appeal.hints.some((h) => h.suggest?.citizen_kind === "prescription_active")) return "prescription_active";
  return "uk_letter_sent";
}

/** Предупреждение, если выбранный вид ответа расходится с тем, что сделано по обращению. */
function citizenKindWarning(appeal: AppealDetail, kind: CitizenAnswerKind): string | null {
  if (kind === "knm_planned" && !appeal.state?.knm_date) {
    return "Проверка по обращению ещё не назначена, поэтому даты в ответе нет. Сначала назначьте проверку.";
  }
  if (kind === "prescription_active" && !appeal.house?.active_prescriptions.length) {
    return "Действующих предписаний по дому нет: проверьте, подходит ли такой ответ.";
  }
  if (kind === "uk_letter_sent" && !appeal.events.some((e) => e.type === "uk_letter_sent" || e.type === "uk_request_sent")) {
    return "Письмо в управляющую компанию по этому обращению ещё не отмечено отправленным.";
  }
  return null;
}

export function DraftModal({ appeal, request, onClose }: { appeal: AppealDetail; request: DraftRequest; onClose: () => void }) {
  const meta = useMeta();
  const { inspectorId } = useInspector();
  const draft = useDraft(appeal.id);
  const addEvent = useAddEvent(appeal.id);
  const kind = request.kind;
  const toCitizen = kind === "citizen_answer";

  const [citizenKind, setCitizenKind] = useState<CitizenAnswerKind>(request.citizenKind ?? defaultCitizenKind(appeal));
  const [company, setCompany] = useState<CompanyBrief | null>(null);
  const [picking, setPicking] = useState(false);
  const [body, setBody] = useState("");
  const [email, setEmail] = useState("");
  const [edited, setEdited] = useState(false);
  const [final, setFinal] = useState(false);
  const [copied, setCopied] = useState<CopyResult | null>(null);
  const letterRef = useRef<HTMLDivElement>(null);

  // Черновик запрашивается при открытии и заново — при смене вида ответа или компании.
  const requestDraft = draft.mutate;
  const companyInn = company?.inn;
  const loadDraft = useCallback(() => {
    requestDraft(
      { kind, citizen_kind: toCitizen ? citizenKind : undefined, uk_inn: toCitizen ? undefined : companyInn },
      {
        onSuccess: (d) => {
          setBody(d.body);
          setEmail(d.to_email ?? "");
          setEdited(false);
          setCopied(null);
        },
      },
    );
  }, [requestDraft, kind, toCitizen, citizenKind, companyInn]);
  useEffect(() => {
    loadDraft();
  }, [loadDraft]);

  const d = draft.isSuccess ? draft.data : null;

  // Поле письма растёт по тексту, чтобы письмо было видно целиком.
  useEffect(() => {
    const field = letterRef.current?.querySelector("textarea");
    if (!field) return;
    field.style.height = "auto";
    field.style.height = `${field.scrollHeight + 2}px`;
  }, [body, d]);

  // Проверка на персональные данные. Пока текст не трогали, верим проверке сервера;
  // после правки проверяем текст заново теми же правилами в браузере.
  const allowApartment = kind === "uk_request" && appeal.problem.apartment;
  const local = useMemo(() => findPersonalData(body, allowApartment), [body, allowApartment]);
  const findings: Finding[] = edited
    ? local
    : (d?.check ?? []).map((name) => ({ name, fragment: local.find((f) => f.name === name)?.fragment ?? "" }));

  const text = body.trim();
  const toName = d?.to_name ?? "";
  // Чего не хватает, чтобы отметить письмо отправленным.
  let missing: string | null = null;
  if (d && !toCitizen && !toName) missing = "Сначала выберите управляющую компанию";
  else if (d && !text) missing = "Письмо пустое";
  const canSend = d != null && missing == null && !addEvent.isPending;

  const send = () => {
    if (!canSend) return;
    if (toCitizen) {
      addEvent.mutate({ type: "citizen_answered", payload: { final, kind: citizenKind, body: text }, author: inspectorId }, { onSuccess: onClose });
    } else {
      const payload: Record<string, unknown> = { body: text, to_email: email.trim(), to_name: toName };
      if (company) payload.uk_inn = company.inn;
      addEvent.mutate({ type: kind === "uk_request" ? "uk_request_sent" : "uk_letter_sent", payload, author: inspectorId }, { onSuccess: onClose });
    }
  };

  const copy = async () => {
    setCopied(await copyText(body, letterRef.current?.querySelector("textarea") ?? null));
  };

  const kinds = meta.data?.citizen_answer_kinds ?? CITIZEN_KINDS;
  const kindWarning = toCitizen ? citizenKindWarning(appeal, citizenKind) : null;
  // Повторный запрос возможен, но о первом нужно напомнить: новый сдвинет срок ответа.
  const sentBefore = kind === "uk_request" ? [...appeal.events].reverse().find((e) => e.type === "uk_request_sent") : undefined;
  const demo = hasDemoPrescription(appeal);

  const footer = (
    <>
      <span className="appeal__foot-note">
        {missing ?? (copied === "selected"
          ? "Буфер обмена недоступен. Текст выделен: нажмите Ctrl+C."
          : "Почта из прототипа не уходит: отправьте письмо сами и отметьте это здесь.")}
      </span>
      <Button disabled={!d || !text} onClick={copy}>{copied === "copied" ? "Скопировано" : "Скопировать текст"}</Button>
      <Button variant="primary" disabled={!canSend} onClick={send}>{addEvent.isPending ? "Сохраняем…" : "Отметить отправленным"}</Button>
    </>
  );

  return (
    <Modal open onClose={onClose} title={DRAFT_TITLE[kind]} footer={footer}>
      {toCitizen ? (
        <fieldset className="appeal__kinds">
          <legend className="field__label">О чём сообщаем заявителю</legend>
          {(Object.keys(kinds) as CitizenAnswerKind[]).map((k) => (
            <label key={k} className="appeal__check">
              <input type="radio" name="citizen-kind" checked={citizenKind === k} onChange={() => setCitizenKind(k)} />
              <span>{kinds[k]}{k === "prescription_active" && demo ? <> <DemoTag /></> : null}</span>
            </label>
          ))}
        </fieldset>
      ) : null}
      {kindWarning ? <Notice tone="warning">{kindWarning}</Notice> : null}
      {sentBefore ? (
        <Notice tone="warning">
          Запрос по этому обращению уже отмечен отправленным {fmtDate(sentBefore.date)}
          {sentBefore.due_date ? `, ответ ждём до ${fmtDate(sentBefore.due_date)}` : ""}. Новый запрос сдвинет срок ответа.
        </Notice>
      ) : null}

      {draft.isError ? (
        <Notice tone="critical">
          <div className="appeal__hint">
            <span>Не удалось подготовить черновик: {draft.error instanceof Error ? draft.error.message : "сервер не ответил"}</span>
            <Button size="small" onClick={loadDraft}>Запросить ещё раз</Button>
          </div>
        </Notice>
      ) : !d ? (
        <Loading text="Готовим черновик…" />
      ) : (
        <>
          {toCitizen ? null : (
            <div className="appeal__recipient">
              {toName ? (
                <>
                  <div className="appeal__recipient-row">
                    <div>
                      <span className="muted">Кому</span> <strong>{toName}</strong>
                      {company ? <span className="appeal__small"> · выбрана вручную, ИНН {company.inn}</span> : null}
                    </div>
                    <Button variant="ghost" size="small" onClick={() => setPicking((v) => !v)}>{picking ? "Оставить эту компанию" : "Выбрать другую компанию"}</Button>
                  </div>
                  <Field label="Почта получателя" hint={email.trim() ? undefined : "В справочнике почты этой компании нет: впишите адрес, на который отправляете письмо"}>
                    <Input type="email" value={email} onChange={(e) => setEmail(e.target.value)} />
                  </Field>
                </>
              ) : (
                <Notice tone="warning">Управляющая компания этого дома неизвестна. Найдите её ниже — черновик подготовится для неё заново.</Notice>
              )}
              {picking || !toName ? <CompanyPicker onPick={(c) => { setCompany(c); setPicking(false); }} /> : null}
              {d.subject || d.due_date ? (
                <div className="appeal__small">
                  {d.subject ? `Тема письма: «${d.subject}». ` : ""}
                  {d.due_date ? `Срок ответа в письме — до ${fmtDate(d.due_date)}.` : ""}
                </div>
              ) : null}
            </div>
          )}

          <div ref={letterRef}>
            <Field label="Текст письма" hint="Текст можно править. Отправленным отметится то, что написано здесь.">
              <Textarea
                className="appeal__letter"
                value={body}
                onChange={(e) => { setBody(e.target.value); setEdited(true); setCopied(null); }}
                spellCheck
              />
            </Field>
          </div>

          {toCitizen ? (
            <label className="appeal__check">
              <input type="checkbox" checked={final} onChange={(e) => setFinal(e.target.checked)} />
              <span>
                Это итоговый ответ
                <span className="appeal__small"> — после него обращение можно закрывать. Без отметки ответ считается промежуточным.</span>
              </span>
            </label>
          ) : findings.length > 0 ? (
            <Notice tone="critical">
              <strong>Проверка нашла в письме лишнее:</strong> {findings.map((f) => (f.fragment ? `${f.name} («${f.fragment}»)` : f.name)).join(", ")}.
              {" "}Уберите это из текста перед отправкой: персональные данные заявителя в управляющую компанию уходить не должны.
            </Notice>
          ) : (
            <div className="appeal__clean">
              <span aria-hidden="true">✓</span> Персональных данных в письме не найдено{edited ? ": текст проверен заново после правки" : ""}
            </div>
          )}

          {!toCitizen && d.apartment_included ? (
            <Notice>Номер квартиры в письме оставлен: без него управляющая компания не найдёт место проблемы.</Notice>
          ) : null}
        </>
      )}

      {addEvent.isError ? <Notice tone="critical">Не удалось сохранить: {addEvent.error instanceof Error ? addEvent.error.message : "сервер не ответил"}</Notice> : null}
    </Modal>
  );
}
