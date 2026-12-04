//! Раздача обращений и перераспределение нагрузки: кому отдать новое обращение, что передать от перегруженных
//! специалистов и как раздать открытые заново.
//!
//! Чистые функции: на вход число открытых обращений у каждого и закрепление за округами, на выход решение.
//! Правило — docs/api.md, раздел «Нагрузка и перераспределение».
//! Везде одно и то же: обращение достаётся наименее загруженному из тех, кто закреплён за его округом; если за округом
//! никого нет или округ не определился, — наименее загруженному из всех. Обращения одного дома держит один инспектор:
//! если по дому уже есть открытые у инспектора этого округа, новое обращение идёт ему, а при разовой раздаче все открытые
//! обращения дома уходят вместе.

use std::collections::{HashMap, HashSet};

/// Закрепление: код округа (пять знаков ОКТМО) и номера специалистов, которые за ним закреплены.
pub type Pools = HashMap<String, Vec<i32>>;

/// Кому из `pool` отдать обращение: у кого открытых меньше всего, при равенстве — меньший номер.
/// `open` — пары (специалист, открытых). Пул пустой или никого из него нет в `open` — выбирают из всех.
pub fn least_loaded(pool: &[i32], open: &[(i32, i64)]) -> Option<i32> {
    let pick = |only: Option<&[i32]>| {
        open.iter()
            .filter(|&&(id, _)| only.is_none_or(|pool| pool.contains(&id)))
            .min_by_key(|&&(id, load)| (load, id))
            .map(|&(id, _)| id)
    };
    pick(Some(pool)).or_else(|| pick(None))
}

/// Кому отдать новое обращение дома: тому из закреплённых за округом (`pool`), у кого по этому дому уже больше всего
/// открытых (`holders` — пары (специалист, открытых по дому)); если таких нет — наименее загруженному из `pool`
/// ([`least_loaded`]). При равенстве побеждает менее загруженный, затем меньший номер. Пул пустой — округ не определился
/// или за ним никого нет, тогда привязка к дому действует на любого специалиста из `open`.
pub fn for_new_appeal(pool: &[i32], open: &[(i32, i64)], holders: &[(i32, i64)]) -> Option<i32> {
    let load = |id: i32| open.iter().find(|&&(who, _)| who == id).map(|&(_, n)| n);
    holders
        .iter()
        .filter(|&&(id, n)| n > 0 && load(id).is_some() && (pool.is_empty() || pool.contains(&id)))
        .min_by_key(|&&(id, n)| (std::cmp::Reverse(n), load(id), id))
        .map(|&(id, _)| id)
        .or_else(|| least_loaded(pool, open))
}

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
/// обращения, по которым работа не начата, уже в порядке передачи. `pool_of` — специалисты, закреплённые за округом
/// обращения: получателя ищут сначала среди них, потом среди всех свободных.
pub fn plan<'a, 'p, A>(
    open_now: &[(i32, i64)],
    movable: &'a HashMap<i32, Vec<A>>,
    pool_of: impl Fn(&A) -> &'p [i32],
) -> Plan<'a, A> {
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
                // у кого сейчас меньше всего открытых; при равенстве — меньший номер. Сначала среди закреплённых
                // за округом обращения, потом среди всех свободных
                let pool = pool_of(appeal);
                let least = |only_pool: bool| {
                    free.iter()
                        .filter(|&&i| !only_pool || pool.contains(&load[i].0))
                        .min_by_key(|&&i| (load[i].1, load[i].0))
                };
                let Some(&dst_pos) = least(true).or_else(|| least(false)) else {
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

/// Открытое обращение для разовой раздачи [`rebalance`].
#[derive(Debug, Clone)]
pub struct Share {
    pub id: i64,
    /// Дом обращения: открытые обращения одного дома раздаются вместе. `None` — дома нет, обращение раздаётся одно.
    pub house: Option<i64>,
    /// Код округа (пять знаков ОКТМО); `None` — округ не определился.
    pub district: Option<String>,
    /// У кого обращение сейчас.
    pub current: Option<i32>,
    /// Обращение остаётся у своего специалиста (например, назначено контрольное мероприятие), но в нагрузке считается.
    pub fixed: bool,
}

/// Открытые обращения одного дома (или одно обращение без дома), которые раздаются вместе.
struct Group<'a> {
    members: Vec<&'a Share>,
    /// Округ группы: первый определившийся среди обращений по номеру.
    district: Option<&'a String>,
    /// У кого остаётся вся группа, если в ней есть закреплённое обращение: у кого таких больше, при равенстве — меньший номер.
    holder: Option<i32>,
}

impl Group<'_> {
    fn held_by(&self, id: i32) -> usize {
        self.members.iter().filter(|m| m.current == Some(id)).count()
    }
}

/// Разовая раздача всех открытых обращений заново: счёт у всех начинается с нуля. Обращения одного дома — одна группа,
/// её ведёт один специалист. Группа с закреплённым обращением (`fixed`: контрольное мероприятие ведёт один человек от
/// начала до конца) достаётся его специалисту, а само закреплённое обращение остаётся у своего, даже если в доме
/// их ведут двое. Остальные группы идут по очереди — сначала те, у кого выбор
/// уже (меньше закреплённых за округом), в округе сначала крупные — и каждая достаётся наименее загруженному из
/// закреплённых за её округом. При равной загрузке остаётся тот, у кого уже больше обращений группы: лишних передач
/// меньше. Возвращает пары (обращение, кому) только для тех, у кого получатель изменился.
pub fn rebalance(inspectors: &[i32], pools: &Pools, appeals: &[Share]) -> Vec<(i64, i32)> {
    let mut by_house: std::collections::BTreeMap<(i64, i64), Vec<&Share>> = std::collections::BTreeMap::new();
    for appeal in appeals {
        let key = appeal.house.map_or((0, appeal.id), |house| (house, 0));
        by_house.entry(key).or_default().push(appeal);
    }
    let mut groups: Vec<Group> = by_house
        .into_values()
        .map(|mut members| {
            members.sort_by_key(|m| m.id);
            let district = members.iter().find_map(|m| m.district.as_ref());
            let mut fixed: Vec<i32> = members.iter().filter(|m| m.fixed).filter_map(|m| m.current).collect();
            fixed.sort_unstable();
            let holder = fixed
                .iter()
                .max_by_key(|&&id| (fixed.iter().filter(|&&f| f == id).count(), std::cmp::Reverse(id)))
                .copied();
            Group { members, district, holder }
        })
        .collect();
    let mut open: Vec<(i32, i64)> = inspectors.iter().map(|&id| (id, 0)).collect();
    let mut owner: HashMap<i64, i32> = HashMap::new();
    let mut take = |open: &mut Vec<(i32, i64)>, group: &Group, to: i32| {
        for member in &group.members {
            // обращение с назначенным КНМ остаётся у своего специалиста, даже если в доме их ведут двое
            let who = if member.fixed { member.current.unwrap_or(to) } else { to };
            if let Some(entry) = open.iter_mut().find(|(id, _)| *id == who) {
                entry.1 += 1;
            }
            owner.insert(member.id, who);
        }
    };
    for group in groups.iter().filter(|g| g.holder.is_some()) {
        if let Some(holder) = group.holder {
            take(&mut open, group, holder);
        }
    }
    groups.retain(|g| g.holder.is_none());
    let pool_of = |g: &Group| g.district.and_then(|d| pools.get(d)).map_or(&[][..], Vec::as_slice);
    let pool_size = |g: &Group| if pool_of(g).is_empty() { usize::MAX } else { pool_of(g).len() };
    groups.sort_by(|a, b| {
        (pool_size(a), a.district, std::cmp::Reverse(a.members.len()), a.members[0].id)
            .cmp(&(pool_size(b), b.district, std::cmp::Reverse(b.members.len()), b.members[0].id))
    });
    for group in &groups {
        let pool = pool_of(group);
        // кандидаты: пул округа или, если его нет, все специалисты
        let mut candidates: Vec<(i32, i64)> = open
            .iter()
            .copied()
            .filter(|&(id, _)| pool.is_empty() || pool.contains(&id))
            .collect();
        if candidates.is_empty() {
            candidates = open.clone();
        }
        let Some(least) = candidates.iter().map(|&(_, load)| load).min() else {
            continue;
        };
        // при равной загрузке — тот, у кого уже больше обращений группы, затем меньший номер
        let to = candidates
            .iter()
            .filter(|&&(_, load)| load == least)
            .max_by_key(|&&(id, _)| (group.held_by(id), std::cmp::Reverse(id)))
            .map(|&(id, _)| id);
        if let Some(to) = to {
            take(&mut open, group, to);
        }
    }
    appeals
        .iter()
        .filter_map(|a| owner.get(&a.id).filter(|&&to| Some(to) != a.current).map(|&to| (a.id, to)))
        .collect()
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
        assert_eq!(plan(&[(1, 20), (2, 20)], &none, |_| &[]).limit, 23);
        assert_eq!(plan(&[(1, 21), (2, 20)], &none, |_| &[]).limit, 24);
        assert_eq!(plan(&[(1, 0), (2, 0)], &none, |_| &[]).limit, 0);
        let empty = plan(&[], &none, |_| &[]);
        assert_eq!((empty.limit, empty.after_min, empty.after_max), (0, 0, 0));
        assert!(empty.moves.is_empty() && empty.from.is_empty());
    }

    #[test]
    fn moves_go_to_the_least_loaded() {
        // среднее 10, предел 12: у первого лишних 18, у четвёртого 3
        let m = movable(&[(1, &[101, 102, 103, 104]), (4, &[401, 402, 403, 404, 405])]);
        let p = plan(&[(1, 30), (2, 2), (3, 3), (4, 15), (5, 0)], &m, |_| &[]);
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
        let p = plan(&[(1, 30), (2, 2)], &m, |_| &[]);
        assert!(p.moves.is_empty() && p.from.is_empty());
        assert_eq!((p.after_min, p.after_max), (2, 30));
        // при равной нагрузке перегруженных нет
        let m = movable(&[(1, &[7])]);
        let p = plan(&[(1, 5), (2, 5)], &m, |_| &[]);
        assert!(p.moves.is_empty());
        // от более загруженного забирают первым; при равенстве — по номеру
        let m = movable(&[(2, &[21]), (3, &[31]), (1, &[11])]);
        let p = plan(&[(1, 9), (2, 9), (3, 12), (4, 0), (5, 0), (6, 0)], &m, |_| &[]);
        assert_eq!(p.limit, 6);
        assert_eq!(p.from, [3, 1, 2]);
        let to: Vec<i32> = p.moves.iter().map(|m| m.to).collect();
        assert_eq!(to, [4, 5, 6]);
    }

    #[test]
    fn transfer_looks_in_the_district_first() {
        // у первого 30 при пределе 12: лишние уходят. Обращения 101 и 102 из округа «A» (пул — 3 и 4), 103 — без округа
        let m = movable(&[(1, &[101, 102, 103])]);
        let pools: Pools = [("A".to_string(), vec![3, 4])].into();
        let pool_of = |a: &i64| -> &[i32] { if *a == 103 { &[] } else { &pools["A"] } };
        let p = plan(&[(1, 30), (2, 0), (3, 2), (4, 2)], &m, pool_of);
        let got: Vec<(i64, i32)> = p.moves.iter().map(|m| (*m.appeal, m.to)).collect();
        // самый свободный вообще — 2, но для округа «A» берут из своих: при равных 2 и 2 — меньший номер, потом тот, у кого меньше
        assert_eq!(got[0], (101, 3));
        assert_eq!(got[1], (102, 4));
        // обращение без округа — наименее загруженному из всех
        assert_eq!(got[2], (103, 2));
    }

    #[test]
    fn transfer_falls_back_when_the_district_has_no_free_inspectors() {
        // закреплённый за округом сам перегружен: получателя ищут среди всех свободных
        let m = movable(&[(1, &[101])]);
        let pools: Pools = [("A".to_string(), vec![1])].into();
        let p = plan(&[(1, 30), (2, 0), (3, 1)], &m, |_| &pools["A"]);
        assert_eq!(p.moves.len(), 1);
        assert_eq!(p.moves[0].to, 2);
    }

    #[test]
    fn least_loaded_picks_from_the_pool_then_from_everyone() {
        let open = [(1, 5), (2, 1), (3, 4), (4, 4)];
        assert_eq!(least_loaded(&[3, 4], &open), Some(3));
        assert_eq!(least_loaded(&[], &open), Some(2));
        assert_eq!(least_loaded(&[9], &open), Some(2));
        assert_eq!(least_loaded(&[1], &[]), None);
    }

    fn share(id: i64, district: Option<&str>, current: i32, fixed: bool) -> Share {
        Share { id, house: None, district: district.map(str::to_string), current: Some(current), fixed }
    }

    fn at_house(house: i64, mut s: Share) -> Share {
        s.house = Some(house);
        s
    }

    #[test]
    fn rebalance_spreads_a_district_evenly_and_keeps_fixed() {
        let pools: Pools = [("A".to_string(), vec![1, 2]), ("B".to_string(), vec![3])].into();
        // шесть обращений округа A у третьего, одно закреплено за ним же; два округа B у первого
        let mut appeals: Vec<Share> = (1..=6).map(|id| share(id, Some("A"), 3, false)).collect();
        appeals.push(share(7, Some("A"), 1, true));
        appeals.push(share(8, Some("B"), 1, false));
        appeals.push(share(9, Some("B"), 1, false));
        let moves = rebalance(&[1, 2, 3], &pools, &appeals);
        let mut owner: HashMap<i64, i32> = appeals.iter().map(|a| (a.id, a.current.unwrap())).collect();
        for (id, to) in &moves {
            owner.insert(*id, *to);
        }
        let count = |who: i32| owner.values().filter(|&&o| o == who).count();
        // у первого уже одно закреплённое: семь обращений округа A делятся 4 и 3; у третьего два обращения B
        assert_eq!((count(1), count(2), count(3)), (4, 3, 2));
        assert_eq!(owner[&7], 1, "закреплённое не передаётся");
        // обращения округа B ушли к закреплённому за ним
        assert!(owner[&8] == 3 && owner[&9] == 3);
        // нечего передавать — ничего и не передаётся
        let again: Vec<Share> = owner.iter().map(|(&id, &to)| share(id, appeals[id as usize - 1].district.as_deref(), to, id == 7)).collect();
        assert!(rebalance(&[1, 2, 3], &pools, &again).is_empty());
    }

    #[test]
    fn rebalance_without_district_goes_to_everyone() {
        let appeals: Vec<Share> = (1..=4).map(|id| share(id, None, 1, false)).collect();
        let moves = rebalance(&[1, 2], &Pools::new(), &appeals);
        let to_second = moves.iter().filter(|m| m.1 == 2).count();
        assert_eq!(to_second, 2);
    }

    #[test]
    fn new_appeal_follows_the_house_inside_the_district() {
        let open = [(1, 9), (2, 3), (3, 4), (17, 0)];
        let pool = [1, 2, 3];
        // по дому открыто у 3 (две) и у 1 (одно): идёт тому, у кого больше, хоть он и не самый свободный
        assert_eq!(for_new_appeal(&pool, &open, &[(1, 1), (3, 2)]), Some(3));
        // при равенстве — менее загруженный
        assert_eq!(for_new_appeal(&pool, &open, &[(1, 2), (3, 2)]), Some(3));
        // ведущий дом из другого округа не в счёт: наименее загруженный из пула
        assert_eq!(for_new_appeal(&pool, &open, &[(17, 5)]), Some(2));
        // по дому ничего не открыто
        assert_eq!(for_new_appeal(&pool, &open, &[]), Some(2));
        // округа нет: привязка к дому действует на любого
        assert_eq!(for_new_appeal(&[], &open, &[(17, 5)]), Some(17));
        assert_eq!(for_new_appeal(&[], &open, &[]), Some(17));
    }

    #[test]
    fn rebalance_keeps_a_house_with_one_inspector() {
        let pools: Pools = [("A".to_string(), vec![1, 2])].into();
        // дом 10: три обращения у разных; дом 11: одно у второго; одиночные 4–6 у третьего
        let mut appeals = vec![
            at_house(10, share(1, Some("A"), 1, false)),
            at_house(10, share(2, Some("A"), 2, false)),
            at_house(10, share(3, Some("A"), 2, false)),
            at_house(11, share(4, Some("A"), 2, false)),
        ];
        appeals.extend((5..=7).map(|id| share(id, Some("A"), 3, false)));
        let moves = rebalance(&[1, 2, 3], &pools, &appeals);
        let mut owner: HashMap<i64, i32> = appeals.iter().map(|a| (a.id, a.current.unwrap())).collect();
        for (id, to) in &moves {
            owner.insert(*id, *to);
        }
        // дом 10 целиком у одного; он остался у второго, у которого уже было два из трёх
        assert!(owner[&1] == owner[&2] && owner[&2] == owner[&3], "{owner:?}");
        assert_eq!(owner[&2], 2);
        // нагрузка: у второго дом из трёх, остальные четыре идут к первому — семь обращений делятся 4 и 3
        let count = |who: i32| owner.values().filter(|&&o| o == who).count();
        assert_eq!(count(3), 0, "все обращения округа A только у 1 и 2");
        assert_eq!((count(1), count(2)), (4, 3));
        // дом 10 не раздвоился и после повторной раздачи
        let again: Vec<Share> = appeals.iter().map(|a| Share { current: Some(owner[&a.id]), ..a.clone() }).collect();
        assert!(rebalance(&[1, 2, 3], &pools, &again).is_empty());
    }

    #[test]
    fn rebalance_gives_the_whole_house_to_the_holder_of_a_fixed_appeal() {
        let pools: Pools = [("A".to_string(), vec![1, 2])].into();
        let appeals = vec![
            at_house(10, share(1, Some("A"), 1, false)),
            at_house(10, share(2, Some("A"), 3, true)),
            at_house(10, share(3, Some("A"), 2, false)),
        ];
        let mut moves = rebalance(&[1, 2, 3], &pools, &appeals);
        moves.sort_unstable();
        // КНМ у третьего: дом остаётся у него, хотя он не закреплён за округом
        assert_eq!(moves, [(1, 3), (3, 3)]);
    }

    #[test]
    fn rebalance_does_not_take_a_fixed_appeal_away_from_its_inspector() {
        let pools: Pools = [("A".to_string(), vec![1, 2])].into();
        // в доме два КНМ у разных: больше у третьего (два), у первого одно — оно остаётся у первого
        let appeals = vec![
            at_house(10, share(1, Some("A"), 1, true)),
            at_house(10, share(2, Some("A"), 3, true)),
            at_house(10, share(3, Some("A"), 3, true)),
            at_house(10, share(4, Some("A"), 2, false)),
        ];
        let moves = rebalance(&[1, 2, 3], &pools, &appeals);
        // не закреплённое идёт к тому, у кого их больше всех, закреплённые не двигаются
        assert_eq!(moves, [(4, 3)]);
    }
}
