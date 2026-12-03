// Повторная проверка письма на персональные данные прямо в браузере.
// Сервер проверяет только свой черновик; когда инспектор правит текст, проверять приходится здесь.
// Правила и названия те же, что на сервере (core/anonymize.py, функция leaks).

export interface Finding { name: string; fragment: string }

// В JavaScript \b и \w не знают кириллицу, поэтому границы слова заданы явно.
const W = "A-Za-z0-9_А-Яа-яЁё";
const START = `(?<![${W}])`;
const END = `(?![${W}])`;

const RULES: { name: string; rx: RegExp }[] = [
  { name: "телефон", rx: new RegExp(`(?:\\+7|${START}8)[\\s\\-(]*\\d{3}[\\s\\-)]*\\d{3}[\\s\\-]*\\d{2}[\\s\\-]*\\d{2}${END}|${START}\\d{2,3}[-\\s]\\d{2}[-\\s]\\d{2}${END}`) },
  { name: "почта", rx: new RegExp(`[${W}.+-]+@[${W}-]+\\.[${W}.-]+`) },
  { name: "документ", rx: new RegExp(`${START}\\d{4}\\s?\\d{6}${END}|${START}\\d{3}-\\d{3}-\\d{3}\\s?\\d{2}${END}|(?:лицев[${W}]+ сч[её]т[${W}]*|л/с)\\s*№?\\s*\\d+`, "i") },
  { name: "ФИО", rx: new RegExp(`${START}[А-ЯЁ][а-яё]+(?:-[А-ЯЁ][а-яё]+)?\\s+[А-ЯЁ][а-яё]+\\s+[А-ЯЁ][а-яё]+(?:вич|вна|ична|ьич|оглы|кызы)${END}`) },
  { name: "ФИО с инициалами", rx: new RegExp(`${START}[А-ЯЁ][а-яё]+\\s+[А-ЯЁ]\\.\\s?[А-ЯЁ]\\.|${START}[А-ЯЁ]\\.\\s?[А-ЯЁ]\\.\\s?[А-ЯЁ][а-яё]+`) },
  { name: "маркер [скрыто]", rx: /\[скрыто\]/ },
];
const APARTMENT = new RegExp(`${START}(?:кв\\.?|квартир[аеуы]?)\\s*№?\\s*\\d+[а-я]?${END}`, "i");

/** Что в тексте письма похоже на персональные данные. Пустой список — ничего не найдено. */
export function findPersonalData(text: string, allowApartment: boolean): Finding[] {
  const found: Finding[] = [];
  for (const { name, rx } of RULES) {
    const m = rx.exec(text);
    if (m) found.push({ name, fragment: m[0].trim() });
  }
  if (!allowApartment) {
    const m = APARTMENT.exec(text);
    if (m) found.push({ name: "номер квартиры", fragment: m[0].trim() });
  }
  return found;
}
