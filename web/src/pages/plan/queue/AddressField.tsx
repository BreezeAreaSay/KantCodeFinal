// Поле адреса с подсказками из реестра домов. Выбор подсказки запоминает дом; адрес можно ввести и без выбора.
import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent } from "react";
import { useHouseSearch } from "../../../api/hooks";
import type { HouseSearchItem } from "../../../api/types";

/** С какой длины строки начинаем искать и сколько ждём после последней нажатой клавиши. */
const MIN_CHARS = 3;
const DELAY_MS = 250;
/** Меньше этой высоты список подсказок не сжимаем, даже если поле у самого низа экрана. */
const MIN_ROOM_PX = 140;

function useDebounced<T>(value: T, ms: number): T {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), ms);
    return () => clearTimeout(timer);
  }, [value, ms]);
  return settled;
}

export function AddressField({ value, house, onChange, disabled }: {
  value: string;
  /** дом, выбранный из подсказок; null — адрес введён вручную */
  house: HouseSearchItem | null;
  onChange: (value: string, house: HouseSearchItem | null) => void;
  disabled?: boolean;
}) {
  const id = useId();
  const listId = `${id}-list`;
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const [place, setPlace] = useState<CSSProperties | null>(null);

  const typed = value.trim();
  const query = useDebounced(typed, DELAY_MS);
  const search = useHouseSearch(house ? "" : query);
  const showing = open && !disabled && !house && typed.length >= MIN_CHARS && query.length >= MIN_CHARS;
  const options = showing ? (search.data ?? []) : [];

  // Список подсказок лежит поверх окна и привязан к полю: место считаем по полю и пересчитываем, если окно сдвинулось.
  useLayoutEffect(() => {
    if (!showing) return;
    const update = () => {
      const rect = inputRef.current?.getBoundingClientRect();
      if (!rect) return;
      const room = Math.max(window.innerHeight - rect.bottom, MIN_ROOM_PX);
      setPlace({ left: rect.left, top: rect.bottom, width: rect.width, "--queue-suggest-room": `${room}px` } as CSSProperties);
    };
    const onScroll = (e: Event) => {
      if (e.target !== listRef.current) update();
    };
    update();
    window.addEventListener("resize", update);
    window.addEventListener("scroll", onScroll, true);
    return () => {
      window.removeEventListener("resize", update);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [showing]);

  // Выбранная стрелками подсказка всегда видна в списке.
  useEffect(() => {
    const list = listRef.current;
    const item = list?.children[active] as HTMLElement | undefined;
    if (!list || !item) return;
    if (item.offsetTop < list.scrollTop) list.scrollTop = item.offsetTop;
    else if (item.offsetTop + item.offsetHeight > list.scrollTop + list.clientHeight) list.scrollTop = item.offsetTop + item.offsetHeight - list.clientHeight;
  }, [active]);

  const choose = (item: HouseSearchItem) => {
    onChange(item.address, item);
    setOpen(false);
    setActive(-1);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      if (!showing) {
        setOpen(true);
        return;
      }
      if (options.length === 0) return;
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : -1;
      setActive((i) => (i < 0 ? (step > 0 ? 0 : options.length - 1) : (i + step + options.length) % options.length));
    } else if (e.key === "Enter") {
      const item = options[active];
      if (item) {
        e.preventDefault();
        choose(item);
      }
    } else if (e.key === "Escape" && showing) {
      // Первое нажатие Esc убирает подсказки, а не закрывает всё окно с набранным текстом.
      e.preventDefault();
      e.stopPropagation();
      setOpen(false);
    }
  };

  let hint = "Начните вводить улицу и номер дома: появятся варианты из реестра. Адрес можно ввести и без выбора.";
  if (house) hint = house.uk_name ? `Дом из реестра. Управляющая компания: ${house.uk_name}.` : "Дом из реестра. Управляющая компания в справочнике не указана.";

  let state: string | null = null;
  if (showing && options.length === 0) {
    if (search.isError) state = "Не удалось получить подсказки. Адрес можно ввести вручную.";
    else if (!search.data || search.isPlaceholderData) state = "Ищем адрес…";
    else state = "В реестре домов такого адреса нет. Обращение можно добавить и так: адрес сохранится, как введён.";
  }

  return (
    <div className="field">
      <label className="field__label" htmlFor={id}>Адрес дома</label>
      <input
        ref={inputRef}
        id={id}
        className="input"
        type="text"
        role="combobox"
        aria-autocomplete="list"
        aria-expanded={options.length > 0}
        aria-controls={options.length > 0 ? listId : undefined}
        aria-activedescendant={options[active] ? `${id}-${active}` : undefined}
        autoComplete="off"
        placeholder="Улица и номер дома"
        value={value}
        disabled={disabled}
        onChange={(e) => {
          onChange(e.target.value, null);
          setOpen(true);
          setActive(-1);
        }}
        onKeyDown={onKeyDown}
        onBlur={() => setOpen(false)}
      />
      {showing && place && options.length > 0 ? (
        // Нажатие мыши не уводит курсор из поля: иначе список закрылся бы раньше, чем сработает выбор.
        <ul ref={listRef} id={listId} role="listbox" aria-label="Дома из реестра" className="queue__suggest" style={place} onMouseDown={(e) => e.preventDefault()}>
          {options.map((item, i) => (
            <li key={item.id} id={`${id}-${i}`} role="option" aria-selected={i === active} className="queue__suggest-item" onClick={() => choose(item)}>
              <span>{item.address}</span>
              <span className="queue__suggest-note">{[item.territory, item.uk_name].filter(Boolean).join(" · ") || "Управляющая компания не указана"}</span>
            </li>
          ))}
        </ul>
      ) : null}
      {showing && place && state ? (
        <div className="queue__suggest queue__suggest-state" style={place} role="status">{state}</div>
      ) : null}
      <span className="field__hint">{hint}</span>
    </div>
  );
}
