// Поиск управляющей компании по названию или ИНН: нужен, когда компания дома неизвестна или указана неверно.
import { useEffect, useState } from "react";
import { useCompanySearch } from "../../../api/hooks";
import type { CompanyBrief } from "../../../api/types";
import { Button, Empty, ErrorBox, Field, Input, Loading } from "../../../ui";

/** Значение, которое меняется не чаще, чем раз в ms: чтобы не слать запрос на каждую букву. */
function useDebounced<T>(value: T, ms: number): T {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), ms);
    return () => clearTimeout(timer);
  }, [value, ms]);
  return settled;
}

export function CompanyPicker({ onPick }: { onPick: (company: CompanyBrief) => void }) {
  const [text, setText] = useState("");
  const search = useDebounced(text.trim(), 250);
  const found = useCompanySearch(search);
  return (
    <div className="appeal__picker">
      <Field label="Найти управляющую компанию" hint="По названию или ИНН. Без запроса показаны компании с наибольшим числом домов.">
        <Input value={text} onChange={(e) => setText(e.target.value)} placeholder="Название или ИНН" autoFocus />
      </Field>
      {found.data ? (
        found.data.length === 0 ? <Empty>Компаний с таким названием или ИНН нет</Empty> : (
          <ul className="appeal__picker-list">
            {found.data.map((c) => (
              <li key={c.inn}>
                <div className="appeal__picker-name">
                  <div>{c.name}</div>
                  <div className="appeal__small">ИНН {c.inn}{c.territory ? ` · ${c.territory}` : ""} · {c.email ?? "почты в справочнике нет"}</div>
                </div>
                <Button size="small" onClick={() => onPick(c)}>Выбрать</Button>
              </li>
            ))}
          </ul>
        )
      ) : found.isError ? <ErrorBox error={found.error} /> : <Loading text="Ищем компании…" />}
    </div>
  );
}
