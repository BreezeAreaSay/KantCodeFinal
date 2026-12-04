//! Перераспределение нагрузки: что передать от перегруженных специалистов и кому.
//!
//! Чистая функция: на вход число открытых обращений у каждого и обращения, которые можно передать, на выход план.
//! Правило — docs/api.md, раздел «Нагрузка и перераспределение».

use std::collections::{HashMap, HashSet};

/// Одна передача: обращение, от кого и кому.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Move<'a, A> {
    pub appeal: &'a A,
    pub from: i32,
    pub to: i32,
}

/// Результат [`plan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan<'a, A> {
    /// Сколько открытых обращений считается нормой: `ceil(1.15 × среднее)`.
    pub limit: i64,
    pub moves: Vec<Move<'a, A>>,
    /// Перегруженные специалисты, у которых что-то забрали: от самого загруженного.
    pub from: Vec<i32>,
    /// Наименьшее и наибольшее число открытых обращений после передачи.
    pub after_min: i64,
    pub after_max: i64,
}

/// `open_now` — пары (специалист, открытых обращений) в порядке номеров специалистов. `movable` — по специалисту
/// обращения, по которым работа не начата, уже в порядке передачи.
pub fn plan<'a, A>(open_now: &[(i32, i64)], movable: &'a HashMap<i32, Vec<A>>) -> Plan<'a, A> {
    let n = open_now.len() as i64;
    let total: i64 = open_now.iter().map(|&(_, open)| open).sum();
    // ceil(1.15 × среднее) в целых числах: дробное 1.15 даёт ошибку округления на ровных значениях
    let limit = if n == 0 {
        0
    } else {
        (115 * total).div_euclid(100 * n) + i64::from((115 * total).rem_euclid(100 * n) != 0)
    };
    let mut load: Vec<(i32, i64)> = open_now.to_vec();
    let mut over: Vec<(i32, i64)> = load
        .iter()
        .copied()
        .filter(|&(_, open)| open > limit)
        .collect();
    over.sort_by_key(|&(id, open)| (-open, id));
    let over: Vec<i32> = over.into_iter().map(|(id, _)| id).collect();
    // свободные — все, кто не перегружен; позиции в `load`, порядок тот же
    let free: Vec<usize> = (0..load.len())
        .filter(|&i| !over.contains(&load[i].0))
        .collect();
    let mut moves = Vec::new();
    if !free.is_empty() {
        for &src in &over {
            let Some(src_pos) = load.iter().position(|&(id, _)| id == src) else {
                continue;
            };
            let excess = usize::try_from(load[src_pos].1 - limit).unwrap_or(0);
            let appeals = movable.get(&src).map_or(&[][..], Vec::as_slice);
            for appeal in appeals.iter().take(excess) {
                // у кого сейчас меньше всего открытых; при равенстве — меньший номер
                let Some(&dst_pos) = free.iter().min_by_key(|&&i| (load[i].1, load[i].0)) else {
                    break;
                };
                load[src_pos].1 -= 1;
                load[dst_pos].1 += 1;
                moves.push(Move {
                    appeal,
                    from: src,
                    to: load[dst_pos].0,
                });
            }
        }
    }
    let given: HashSet<i32> = moves.iter().map(|m| m.from).collect();
    Plan {
        limit,
        from: over.into_iter().filter(|id| given.contains(id)).collect(),
        after_min: load.iter().map(|&(_, open)| open).min().unwrap_or(0),
        after_max: load.iter().map(|&(_, open)| open).max().unwrap_or(0),
        moves,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn movable(pairs: &[(i32, &[i64])]) -> HashMap<i32, Vec<i64>> {
        pairs.iter().map(|&(id, a)| (id, a.to_vec())).collect()
    }

    #[test]
    fn limit_is_ceil_in_integers() {
        let none = HashMap::<i32, Vec<i64>>::new();
        // 1.15 × 20 = 23 ровно: в дробных числах вышло бы 24
        assert_eq!(plan(&[(1, 20), (2, 20)], &none).limit, 23);
        assert_eq!(plan(&[(1, 21), (2, 20)], &none).limit, 24);
        assert_eq!(plan(&[(1, 0), (2, 0)], &none).limit, 0);
        let empty = plan(&[], &none);
        assert_eq!((empty.limit, empty.after_min, empty.after_max), (0, 0, 0));
        assert!(empty.moves.is_empty() && empty.from.is_empty());
    }

    #[test]
    fn moves_go_to_the_least_loaded() {
        // среднее 10, предел 12: у первого лишних 18, у четвёртого 3
        let m = movable(&[(1, &[101, 102, 103, 104]), (4, &[401, 402, 403, 404, 405])]);
        let p = plan(&[(1, 30), (2, 2), (3, 3), (4, 15), (5, 0)], &m);
        assert_eq!(p.limit, 12);
        let got: Vec<(i64, i32, i32)> = p.moves.iter().map(|m| (*m.appeal, m.from, m.to)).collect();
        assert_eq!(
            got,
            [
                (101, 1, 5),
                (102, 1, 5),
                (103, 1, 2),
                (104, 1, 5),
                (401, 4, 2),
                (402, 4, 3),
                (403, 4, 5),
            ]
        );
        assert_eq!(p.from, [1, 4]);
        assert_eq!((p.after_min, p.after_max), (4, 26));
    }

    #[test]
    fn nothing_to_give_or_nobody_to_take() {
        // перегружен, но передавать нечего: в `from` его нет
        let m = movable(&[(2, &[7])]);
        let p = plan(&[(1, 30), (2, 2)], &m);
        assert!(p.moves.is_empty() && p.from.is_empty());
        assert_eq!((p.after_min, p.after_max), (2, 30));
        // при равной нагрузке перегруженных нет
        let m = movable(&[(1, &[7])]);
        let p = plan(&[(1, 5), (2, 5)], &m);
        assert!(p.moves.is_empty());
        // от более загруженного забирают первым; при равенстве — по номеру
        let m = movable(&[(2, &[21]), (3, &[31]), (1, &[11])]);
        let p = plan(&[(1, 9), (2, 9), (3, 12), (4, 0), (5, 0), (6, 0)], &m);
        assert_eq!(p.limit, 6);
        assert_eq!(p.from, [3, 1, 2]);
        let to: Vec<i32> = p.moves.iter().map(|m| m.to).collect();
        assert_eq!(to, [4, 5, 6]);
    }
}
