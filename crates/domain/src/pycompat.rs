//! Мелочи, в которых Python и Rust расходятся: что считать пробелом, `\w` и `\s` в шаблонах, `int()` для цифр Юникода.
//!
//! Правила перенесены с Python и должны давать тот же ответ, поэтому шаблоны пишутся как в Python
//! и переводятся [`translate`], а пробелы режутся функциями отсюда, а не `str::trim`.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

/// Пробел в понимании Python (`str.isspace`, `\s`): пробелы Юникода и разделители U+001C–U+001F.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `str.strip()`.
pub(crate) fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// `str.split()` без аргументов: слова без пустых кусков.
pub(crate) fn split_ws(s: &str) -> impl DoubleEndedIterator<Item = &str> {
    s.split(is_space).filter(|w| !w.is_empty())
}

/// `re.sub(r"\s+", " ", s)`.
pub(crate) fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        if is_space(c) {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

/// `s.lower().replace("ё", "е")`.
pub(crate) fn lower_e(s: &str) -> String {
    s.to_lowercase().replace('ё', "е")
}

/// Шаблон, переведённый [`translate`].
pub(crate) struct Translated {
    pub source: String,
    /// В шаблоне есть `\b` или `\B`: искать надо по [`shadow`] текста.
    pub boundary: bool,
    /// Тот же шаблон без `\b` и `\B`. Находит всё, что находит `source`, и, возможно, лишнее.
    pub relaxed: String,
}

/// Переводит шаблон из диалекта Python `re` в диалект крейта `regex`.
///
/// `\w` в Python — буквы, любые числовые знаки и «_» (в `regex` сюда попадают ещё диакритика и нет «²»),
/// `\s` включает U+001C–U+001F, `\Z` — конец строки. Остальное совпадает. `\W` и `\S` внутри `[...]`
/// не переводятся.
pub(crate) fn translate(pattern: &str) -> Translated {
    const W: &str = r"\p{L}\p{N}_";
    const S: &str = r"\s\x1c-\x1f";
    let mut out = String::with_capacity(pattern.len() + 16);
    let mut relaxed = String::with_capacity(pattern.len() + 16);
    let mut chars = pattern.chars().peekable();
    let mut in_class = false;
    let mut class_start = false; // сразу после «[» или «[^» скобка «]» — обычный символ
    while let Some(c) = chars.next() {
        let done = out.len();
        let mut is_boundary = false;
        match c {
            '\\' => {
                match chars.next() {
                    Some('w') if in_class => out.push_str(W),
                    Some('w') => out.extend(["[", W, "]"]),
                    Some('W') if !in_class => out.extend(["[^", W, "]"]),
                    Some('s') if in_class => out.push_str(S),
                    Some('s') => out.extend(["[", S, "]"]),
                    Some('S') if !in_class => out.extend(["[^", S, "]"]),
                    Some('Z') if !in_class => out.push_str(r"\z"),
                    Some(e) => {
                        is_boundary = !in_class && matches!(e, 'b' | 'B');
                        out.extend(['\\', e]);
                    }
                    None => out.push('\\'),
                }
                class_start = false;
            }
            '[' if !in_class => {
                in_class = true;
                class_start = true;
                out.push('[');
                if chars.next_if_eq(&'^').is_some() {
                    out.push('^');
                }
            }
            ']' if in_class && !class_start => {
                in_class = false;
                out.push(']');
            }
            _ => {
                out.push(c);
                class_start = false;
            }
        }
        if !is_boundary {
            relaxed.push_str(&out[done..]);
        }
    }
    Translated {
        boundary: relaxed.len() != out.len(),
        source: out,
        relaxed,
    }
}

// Граница слова `\b` зависит от того, какие символы считать словесными, а тут Python и `regex` расходятся:
// «²», «½» и другие числовые знаки словесные только в Python; диакритика, невидимый соединитель U+200D,
// «‿», «Ⓐ» — только в `regex`. Просмотра назад в `regex` нет, поэтому `\b` своим шаблоном не выразить.
static WORD_DISAGREE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\w~~[\p{L}\p{N}_]]").expect("класс спорных символов"));
static PY_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[\p{L}\p{N}_]$").expect("класс словесных символов"));

/// «Тень» текста для поиска с `\b`: каждый спорный символ заменён символом той же длины в байтах,
/// о котором Python и `regex` согласны (буква, если в Python он словесный, иначе значок).
/// Найденные в тени границы вхождений годятся для самого текста. Наши шаблоны ни спорных символов,
/// ни их замен отдельно не называют, поэтому на остальное сопоставление подмена не влияет.
pub(crate) fn shadow(text: &str) -> Cow<'_, str> {
    if text.is_ascii() {
        return Cow::Borrowed(text);
    }
    let mut out = String::new();
    let mut last = 0;
    for m in WORD_DISAGREE.find_iter(text) {
        out.push_str(&text[last..m.start()]);
        out.push(match (PY_WORD.is_match(m.as_str()), m.len()) {
            (true, 2) => 'א',
            (true, 3) => 'あ',
            (true, _) => '𠀀',
            (false, 2) => '¤',
            (false, 3) => '•',
            (false, _) => '🟠',
        });
        last = m.end();
    }
    if last == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[last..]);
    Cow::Owned(out)
}

/// Шаблон из кода, написанный как в Python. Компилируется один раз; `\b` работает как в Python.
pub(crate) struct PyRegex {
    rx: Regex,
    /// Для шаблонов с `\b`: тот же шаблон без границ слова. Юникодную `\b` движок `regex` на кириллице
    /// ищет медленным способом, а шаблон без неё — быстрым; если он ничего не нашёл, искать с `\b` незачем.
    relaxed: Option<Regex>,
}

impl PyRegex {
    pub(crate) fn new(pattern: &str) -> Self {
        let translated = translate(pattern);
        let compile = |source: &str| {
            Regex::new(source)
                .unwrap_or_else(|e| panic!("шаблон {pattern:?} не компилируется: {e}"))
        };
        PyRegex {
            rx: compile(&translated.source),
            relaxed: translated.boundary.then(|| compile(&translated.relaxed)),
        }
    }

    /// Текст, по которому искать, или `None`, если вхождений заведомо нет.
    fn hay<'t>(&self, text: &'t str) -> Option<Cow<'t, str>> {
        match &self.relaxed {
            None => Some(Cow::Borrowed(text)),
            Some(relaxed) => relaxed.is_match(text).then(|| shadow(text)),
        }
    }

    /// `re.search(...) is not None`.
    pub(crate) fn is_match(&self, text: &str) -> bool {
        self.hay(text).is_some_and(|hay| self.rx.is_match(&hay))
    }

    /// Группы 1..=N первого вхождения; несработавшая группа — пустая строка.
    pub(crate) fn groups<'t, const N: usize>(&self, text: &'t str) -> Option<[&'t str; N]> {
        let hay = self.hay(text)?;
        let caps = self.rx.captures(&hay)?;
        Some(std::array::from_fn(|i| {
            caps.get(i + 1).map_or("", |g| &text[g.range()])
        }))
    }

    /// `re.subn(pattern, rep, text)`: текст после замены всех вхождений и их число.
    pub(crate) fn subn<'t>(&self, text: &'t str, rep: &str) -> (Cow<'t, str>, usize) {
        let Some(hay) = self.hay(text) else {
            return (Cow::Borrowed(text), 0);
        };
        let mut out = String::new();
        let (mut last, mut hits) = (0, 0);
        for m in self.rx.find_iter(&hay) {
            out.push_str(&text[last..m.start()]);
            out.push_str(rep);
            last = m.end();
            hits += 1;
        }
        if hits == 0 {
            return (Cow::Borrowed(text), 0);
        }
        out.push_str(&text[last..]);
        (Cow::Owned(out), hits)
    }

    /// `re.sub(pattern, rep, text)`.
    pub(crate) fn sub<'t>(&self, text: &'t str, rep: &str) -> Cow<'t, str> {
        self.subn(text, rep).0
    }

    /// `re.sub(pattern, r"\1", text)`: от каждого вхождения остаётся первая группа.
    pub(crate) fn sub_group1<'t>(&self, text: &'t str) -> Cow<'t, str> {
        let Some(hay) = self.hay(text) else {
            return Cow::Borrowed(text);
        };
        let mut out = String::new();
        let mut last = None;
        for caps in self.rx.captures_iter(&hay) {
            let whole = caps.get(0).expect("нулевая группа есть всегда");
            out.push_str(&text[last.unwrap_or(0)..whole.start()]);
            if let Some(g) = caps.get(1) {
                out.push_str(&text[g.range()]);
            }
            last = Some(whole.end());
        }
        match last {
            None => Cow::Borrowed(text),
            Some(last) => {
                out.push_str(&text[last..]);
                Cow::Owned(out)
            }
        }
    }
}

/// Шаблон из кода: написан как в Python, компилируется один раз.
pub(crate) fn rx(pattern: &str) -> PyRegex {
    PyRegex::new(pattern)
}

static DIGIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d$").expect("класс цифр"));

fn is_digit(c: char) -> bool {
    c.is_ascii_digit() || (!c.is_ascii() && DIGIT.is_match(c.encode_utf8(&mut [0; 4])))
}

/// Значение десятичной цифры любого письма: в Юникоде они идут десятками подряд от нуля.
fn digit_value(c: char) -> Option<u64> {
    if let Some(d) = c.to_digit(10) {
        return Some(u64::from(d));
    }
    if !is_digit(c) {
        return None;
    }
    let mut start = c as u32;
    while let Some(prev) = start.checked_sub(1).and_then(char::from_u32)
        && is_digit(prev)
    {
        start -= 1;
    }
    Some(u64::from((c as u32 - start) % 10))
}

/// `int(s)` для строки из цифр (`\d+`). `None`, если число не помещается в `u64` или в строке не цифра.
pub(crate) fn int(s: &str) -> Option<u64> {
    if s.is_empty() {
        return None;
    }
    s.chars().try_fold(0u64, |acc, c| {
        acc.checked_mul(10)?.checked_add(digit_value(c)?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translate_classes() {
        let t = |p: &str| translate(p).source;
        assert_eq!(t(r"запах\w* газа"), r"запах[\p{L}\p{N}_]* газа");
        assert_eq!(t(r"[\w.+-]+@"), r"[\p{L}\p{N}_.+-]+@");
        assert_eq!(t(r"[\s\-(]*\d{3}"), r"[\s\x1c-\x1f\-(]*\d{3}");
        assert_eq!(t(r"\s+([,.;:!?])"), r"[\s\x1c-\x1f]+([,.;:!?])");
        assert_eq!(
            t(r"[]\w]\w[^]\s]\S"),
            r"[]\p{L}\p{N}_][\p{L}\p{N}_][^]\s\x1c-\x1f][^\s\x1c-\x1f]"
        );
        assert_eq!(t(r"\[скрыто\]\Z"), r"\[скрыто\]\z");
        assert!(translate(r"\bкв\.").boundary && translate(r"а\Bб").boundary);
        assert_eq!(
            translate(r"(?:\+7|\b8)\d\b[\b]\\b").relaxed,
            r"(?:\+7|8)\d[\b]\\b"
        );
        assert!(!translate(r"кв\.[\b]").boundary && !translate(r"\\b").boundary);
    }

    /// После подмены `regex` считает словесными ровно те символы, что и Python: проверено на всём Юникоде.
    #[test]
    fn shadow_makes_word_chars_agree() {
        let all: String = (0..=0x10FFFF).filter_map(char::from_u32).collect();
        let shade = shadow(&all);
        assert_eq!(shade.len(), all.len());
        let starts = |rx: &str, text: &str| {
            Regex::new(rx)
                .unwrap()
                .find_iter(text)
                .map(|m| m.start())
                .collect::<Vec<_>>()
        };
        assert_eq!(starts(r"\w", &shade), starts(r"[\p{L}\p{N}_]", &all));
        let changed = all.chars().zip(shade.chars()).filter(|(a, b)| a != b);
        assert!(
            changed
                .clone()
                .all(|(a, b)| a.len_utf8() == b.len_utf8() && !a.is_ascii())
        );
        assert!(changed.count() > 2000);
        // замены сами не спорные, не пробелы и не цифры
        for c in ['א', 'あ', '𠀀', '¤', '•', '🟠'] {
            assert_eq!(shadow(&c.to_string()), c.to_string());
            assert!(!is_space(c) && !is_digit(c));
        }
        assert!(matches!(shadow("обычный текст, д. 5"), Cow::Borrowed(_)));
    }

    #[test]
    fn boundary_like_python() {
        // «²» в Python словесный, знак ударения и вариант начертания эмодзи — нет
        assert!(!rx(r"\bкв\b").is_match("кв²"));
        assert!(rx(r"\bкв\b").is_match("кв\u{301} 5"));
        assert!(rx(r"\b8\d{10}\b").is_match("\u{260e}\u{fe0f}89001112233"));
        assert_eq!(
            rx(r"\b(\d+)\b").groups::<1>("\u{fe0f}12\u{200d} и 5"),
            Some(["12"])
        );
        assert_eq!(
            rx(r"\bа\b").subn("а\u{200d}а ½а а", "_"),
            ("_\u{200d}_ ½а _".into(), 3)
        );
        assert_eq!(rx(r"\s+([,.])").sub_group1("а , б\u{1c}. в"), "а, б. в");
        assert!(matches!(rx(r"\bа\b").sub("нет", "_"), Cow::Borrowed("нет")));
    }

    #[test]
    fn spaces_like_python() {
        assert_eq!(strip("\u{1f} \u{a0}а б\n\u{1c}"), "а б");
        assert_eq!(
            split_ws(" а\u{1d}б  в ").collect::<Vec<_>>(),
            ["а", "б", "в"]
        );
        assert_eq!(collapse_ws(" а \n\t б\u{1e}"), " а б ");
        assert!(rx(r"^\s$").is_match("\u{1c}") && !rx(r"^\s$").is_match("\u{200b}"));
        assert!(rx(r"^\w+$").is_match("м²") && !rx(r"^\w+$").is_match("а\u{301}"));
    }

    #[test]
    fn int_like_python() {
        assert_eq!(int("0037"), Some(37));
        assert_eq!(int("１２"), Some(12)); // полноширинные цифры
        assert_eq!(int("٣٤"), Some(34)); // арабские
        assert_eq!(int("𝟗"), Some(9)); // математические: пять десятков подряд
        assert_eq!(int("18446744073709551615"), Some(u64::MAX));
        assert_eq!(int("18446744073709551616"), None);
        assert_eq!(int(""), None);
        assert_eq!(int("1a"), None);
    }
}
