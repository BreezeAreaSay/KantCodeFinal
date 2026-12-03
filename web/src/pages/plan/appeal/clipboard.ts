// Копирование текста письма. Буфер обмена доступен не везде (например, сайт открыт не по https),
// поэтому есть запасной способ: выделить текст в поле и скопировать командой браузера.

export type CopyResult = "copied" | "selected";

/** "copied" — текст в буфере; "selected" — скопировать не вышло, текст выделен в поле, осталось нажать Ctrl+C. */
export async function copyText(text: string, field: HTMLTextAreaElement | null): Promise<CopyResult> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return "copied";
    }
  } catch {
    /* буфер запрещён — пробуем запасной способ */
  }
  if (!field) return "selected";
  field.focus();
  field.select();
  try {
    return document.execCommand("copy") ? "copied" : "selected";
  } catch {
    return "selected";
  }
}
