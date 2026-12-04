//! Мелочи, которые в Python и pandas устроены по-своему, а результат загрузки от них зависит.

use std::collections::HashMap;

/// `repr(float)`: кратчайшая запись, которая читается обратно в то же число.
/// Экспонента — при порядке меньше -4 или от 16, как в Python.
pub fn float_repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf" } else { "-inf" }.into();
    }
    // «3.392373e4»: цифры те же, что у repr, остаётся расставить точку
    let sci = format!("{x:e}");
    let (mantissa, exp) = sci.split_once('e').expect("в записи есть экспонента");
    let exp: i32 = exp.parse().expect("экспонента — целое");
    let sign = if mantissa.starts_with('-') { "-" } else { "" };
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    if !(-4..16).contains(&exp) {
        let (head, tail) = digits.split_at(1);
        let dot = if tail.is_empty() { "" } else { "." };
        let exp_sign = if exp < 0 { '-' } else { '+' };
        return format!("{sign}{head}{dot}{tail}e{exp_sign}{:02}", exp.abs());
    }
    if exp < 0 {
        return format!("{sign}0.{}{digits}", "0".repeat((-exp - 1) as usize));
    }
    let int_len = exp as usize + 1;
    if digits.len() <= int_len {
        format!("{sign}{digits}{}.0", "0".repeat(int_len - digits.len()))
    } else {
        let (int, frac) = digits.split_at(int_len);
        format!("{sign}{int}.{frac}")
    }
}

/// Число из ячейки Excel строкой, как его отдаёт pandas с `dtype=str`:
/// целое значение — без дробной части (`25000`), дробное — как `repr(float)` (`33923.73`).
pub fn number_text(x: f64) -> String {
    if x == 0.0 {
        "0".into()
    } else if x.is_finite() && x == x.trunc() {
        format!("{x:.0}")
    } else {
        float_repr(x)
    }
}

/// `Series.value_counts()` из pandas 3: по убыванию числа, при равенстве — в порядке первого появления.
pub fn value_counts<'a>(values: impl IntoIterator<Item = &'a str>) -> Vec<(&'a str, usize)> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    let mut place: HashMap<&str, usize> = HashMap::new();
    for v in values {
        let i = *place.entry(v).or_insert_with(|| {
            counts.push((v, 0));
            counts.len() - 1
        });
        counts[i].1 += 1;
    }
    counts.sort_by_key(|&(_, n)| std::cmp::Reverse(n)); // сортировка устойчивая
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ответы посчитаны в Python 3.12: `repr(x)` и `str(int(x)) if int(x) == x else repr(x)`.
    #[test]
    fn floats_like_python() {
        let repr = [
            (0.1, "0.1"),
            (1e-5, "1e-05"),
            (1.5e-7, "1.5e-07"),
            (123456789.125, "123456789.125"),
            (1e16, "1e+16"),
            (1.5e16, "1.5e+16"),
            (1e22, "1e+22"),
            (5e-324, "5e-324"),
            (0.0001, "0.0001"),
            (0.00012345, "0.00012345"),
            (1234567890123456.8, "1234567890123456.8"),
            (-0.5, "-0.5"),
            (20.0, "20.0"),
            (54.646474, "54.646474"),
            (0.0, "0.0"),
        ];
        for (x, text) in repr {
            assert_eq!(float_repr(x), text);
        }
        let cell = [
            (25000.0, "25000"),
            (33923.73, "33923.73"),
            (1e16, "10000000000000000"),
            (1e22, "10000000000000000000000"),
            (9007199254740992.0, "9007199254740992"),
            (1e-5, "1e-05"),
            (-0.0, "0"),
            (-3.0, "-3"),
            (2.5, "2.5"),
        ];
        for (x, text) in cell {
            assert_eq!(number_text(x), text);
        }
    }

    #[test]
    fn value_counts_keeps_first_seen_on_ties() {
        let got = value_counts(["б", "а", "в", "а", "б", "г", "в", "д", "е", "е"]);
        let want = [("б", 2), ("а", 2), ("в", 2), ("е", 2), ("г", 1), ("д", 1)];
        assert_eq!(got, want);
    }
}
