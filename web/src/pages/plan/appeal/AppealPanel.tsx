// Карточка обращения — правая часть плана на день.
// Сверху вниз: шапка с состоянием и действиями, подсказки, причины приоритета, текст; рядом — дом; в конце — журнал.
import { useEffect, useRef, useState } from "react";
import { useAddEvent, useAppeal } from "../../../api/hooks";
import type { AppealDetail } from "../../../api/types";
import { useInspector } from "../../../state/inspector";
import { Button, Empty, ErrorBox, Loading } from "../../../ui";
import { ActionModal } from "./ActionModal";
import { Actions } from "./Actions";
import { AppealHeader } from "./AppealHeader";
import { AppealText } from "./AppealText";
import { DraftModal } from "./DraftModal";
import { EventLog } from "./EventLog";
import { Hints } from "./Hints";
import { HouseBlock } from "./HouseBlock";
import { PriorityBlock } from "./PriorityBlock";
import { canAct, type DraftRequest, type SmallAction } from "./labels";
import "./appeal.css";

export function AppealPanel({ appealId }: { appealId: number | null }) {
  const id = appealId != null && Number.isInteger(appealId) ? appealId : null;
  const appeal = useAppeal(id);
  const root = useRef<HTMLDivElement>(null);

  // Панель прокручивается сама: при переходе к другому обращению возвращаемся к его началу.
  const shownId = useRef(id);
  useEffect(() => {
    if (shownId.current === id) return;
    shownId.current = id;
    root.current?.scrollIntoView({ block: "start" });
  }, [id]);

  let content;
  if (id == null) content = <Empty>Выберите обращение в очереди слева</Empty>;
  else if (appeal.data) content = <AppealView key={appeal.data.id} appeal={appeal.data} />;
  else if (appeal.isError) content = <ErrorBox error={appeal.error} />;
  else content = <Loading text="Загружаем обращение…" />;

  return <div className="appeal" ref={root}>{content}</div>;
}

/** Обращение закрыли по ошибке — одной кнопкой возвращаем его в очередь. */
function Reopen({ appeal }: { appeal: AppealDetail }) {
  const { inspectorId } = useInspector();
  const add = useAddEvent(appeal.id);
  return (
    <div className="appeal__actions">
      <div className="appeal__actions-row">
        <Button disabled={add.isPending} onClick={() => add.mutate({ type: "reopened", author: inspectorId })}>Вернуть в работу</Button>
        {add.isError ? <span role="alert">{add.error instanceof Error ? add.error.message : "Не удалось вернуть обращение"}</span> : null}
      </div>
    </div>
  );
}

function AppealView({ appeal }: { appeal: AppealDetail }) {
  const [draft, setDraft] = useState<DraftRequest | null>(null);
  const [action, setAction] = useState<SmallAction | null>(null);
  const active = canAct(appeal);
  // вернуть можно только то, что закрыли в этой системе; старые обращения с ответом из выгрузки — нет
  const closedHere = !appeal.is_open && appeal.events.some((e) => e.type === "closed");

  // После закрытия окна возвращаем фокус на кнопку, которая его открыла.
  const opener = useRef<HTMLElement | null>(null);
  const remember = () => {
    opener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  };
  const openDraft = (r: DraftRequest) => {
    remember();
    setDraft(r);
  };
  const openAction = (a: SmallAction) => {
    remember();
    setAction(a);
  };
  const windowOpen = draft != null || action != null;
  useEffect(() => {
    if (!windowOpen && opener.current?.isConnected) opener.current.focus();
  }, [windowOpen]);

  return (
    <>
      <div className="appeal__frame">
        <div className="appeal__grid">
          <div className="appeal__main">
            <AppealHeader appeal={appeal}>
              {active ? <Actions appeal={appeal} onDraft={openDraft} onAction={openAction} /> : null}
              {closedHere ? <Reopen appeal={appeal} /> : null}
            </AppealHeader>
            {active ? <Hints appeal={appeal} onDraft={openDraft} /> : null}
            <PriorityBlock appeal={appeal} onFixProblem={active ? () => openAction("problem_changed") : undefined} />
            <AppealText appeal={appeal} />
          </div>
          <aside className="appeal__side" aria-label="Дом">
            <HouseBlock appeal={appeal} />
          </aside>
          <div className="appeal__journal">
            <EventLog appeal={appeal} />
          </div>
        </div>
      </div>
      {/* Окна стоят вне рамки с раскладкой: её ограничения на них не действуют. */}
      {active && draft ? <DraftModal appeal={appeal} request={draft} onClose={() => setDraft(null)} /> : null}
      {active && action ? <ActionModal appeal={appeal} action={action} onClose={() => setAction(null)} /> : null}
    </>
  );
}
