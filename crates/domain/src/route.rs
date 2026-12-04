//! Порядок объезда точек на день: ближайший сосед, затем улучшение перестановками (2-opt).
//!
//! Расстояния — по прямой. Для 5–10 выездов в день этого достаточно; дорогу по этому порядку рисует карта.

use std::f64::consts::PI;
use std::hint::black_box;

use serde::{Deserialize, Serialize};

/// Точка: (широта, долгота) в градусах.
pub type Point = (f64, f64);

/// Результат [`best_order`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Route {
    /// Индексы точек в порядке объезда.
    pub order: Vec<usize>,
    /// Длина круга от старта и обратно, до десятых.
    pub km: f64,
}

/// Квадрат так же, как `x ** 2` в Python: через `pow` из libm. Он не всегда равен `x * x` до последнего бита,
/// а `black_box` не даёт компилятору заменить вызов умножением.
fn sq(x: f64) -> f64 {
    x.powf(black_box(2.0))
}

/// Расстояние по прямой между двумя точками, км.
pub fn km(a: Point, b: Point) -> f64 {
    let rad = |deg: f64| deg * (PI / 180.0);
    let (lat1, lon1, lat2, lon2) = (rad(a.0), rad(a.1), rad(b.0), rad(b.1));
    let h =
        sq(((lat2 - lat1) / 2.0).sin()) + lat1.cos() * lat2.cos() * sq(((lon2 - lon1) / 2.0).sin());
    2.0 * 6371.0 * h.sqrt().asin()
}

fn length(start: Point, pts: &[Point], order: &[usize]) -> f64 {
    let (mut total, mut cur) = (0.0, start);
    for &i in order {
        total += km(cur, pts[i]);
        cur = pts[i];
    }
    total + km(cur, start)
}

/// `round(x, 1)` из Python: до десятых по точному двоичному значению, ровно половина — к чётной цифре.
fn round1(x: f64) -> f64 {
    format!("{x:.1}").parse().unwrap_or(x)
}

/// `start` и `pts` — пары (широта, долгота). Возвращает порядок индексов и длину круга от старта и обратно.
pub fn best_order(start: Point, pts: &[Point]) -> Route {
    if pts.is_empty() {
        return Route {
            order: Vec::new(),
            km: 0.0,
        };
    }
    let mut left: Vec<usize> = (0..pts.len()).collect();
    let mut order = Vec::with_capacity(pts.len());
    let mut cur = start;
    while !left.is_empty() {
        // ближайшая из оставшихся; при равенстве — с меньшим индексом
        let (mut best, mut best_km) = (0, km(cur, pts[left[0]]));
        for (pos, &i) in left.iter().enumerate().skip(1) {
            let d = km(cur, pts[i]);
            if d < best_km {
                (best, best_km) = (pos, d);
            }
        }
        let next = left.remove(best);
        order.push(next);
        cur = pts[next];
    }
    let mut best_len = length(start, pts, &order);
    let mut improved = true;
    while improved {
        improved = false;
        for i in 0..order.len() - 1 {
            for j in i + 1..order.len() {
                order[i..=j].reverse();
                let cand_len = length(start, pts, &order);
                if cand_len + 1e-9 < best_len {
                    best_len = cand_len;
                    improved = true;
                } else {
                    order[i..=j].reverse(); // не лучше: возвращаем как было
                }
            }
        }
    }
    Route {
        order,
        km: round1(best_len),
    }
}

/// Длина пути по прямой: от `from` через точки `order` и, если задан `end`, до него.
fn path_km(from: Point, pts: &[Point], order: &[usize], end: Option<Point>) -> f64 {
    let (mut total, mut cur) = (0.0, from);
    for &i in order {
        total += km(cur, pts[i]);
        cur = pts[i];
    }
    total + end.map_or(0.0, |e| km(cur, e))
}

/// Кратчайший обход точек `idx` от `from` (ближайший сосед, затем 2-opt); `end` — куда прийти в конце, если нужно.
fn shortest(from: Point, pts: &[Point], idx: &[usize], end: Option<Point>) -> Vec<usize> {
    let mut left = idx.to_vec();
    let mut order = Vec::with_capacity(left.len());
    let mut cur = from;
    while !left.is_empty() {
        let pos = (0..left.len())
            .min_by(|&a, &b| km(cur, pts[left[a]]).total_cmp(&km(cur, pts[left[b]])))
            .unwrap_or(0);
        let next = left.remove(pos);
        order.push(next);
        cur = pts[next];
    }
    let mut best = path_km(from, pts, &order, end);
    let mut improved = order.len() > 1;
    while improved {
        improved = false;
        for i in 0..order.len() - 1 {
            for j in i + 1..order.len() {
                order[i..=j].reverse();
                let cand = path_km(from, pts, &order, end);
                if cand + 1e-9 < best {
                    best = cand;
                    improved = true;
                } else {
                    order[i..=j].reverse();
                }
            }
        }
    }
    order
}

/// Порядок объезда с учётом срочности.
///
/// `stops` — точки и их очередь: 1 — срочно (авария или угроза жизни), 2 — раньше остальных, 3 — обычные.
/// Сначала объезжаются все точки первой очереди, потом второй, потом остальные; внутри очереди — кратчайшим путём
/// от того места, где инспектор окажется к её началу. Срочность важнее расстояния: дальний срочный выезд идёт
/// раньше ближнего обычного. `round_trip` — вернуться ли в конце в точку старта. `km` — длина пути по прямой.
pub fn plan_route(start: Point, stops: &[(Point, u8)], round_trip: bool) -> Route {
    let pts: Vec<Point> = stops.iter().map(|s| s.0).collect();
    let mut tiers: Vec<u8> = stops.iter().map(|s| s.1).collect();
    tiers.sort_unstable();
    tiers.dedup();
    let end = round_trip.then_some(start);
    let (mut order, mut cur) = (Vec::with_capacity(stops.len()), start);
    for (k, &tier) in tiers.iter().enumerate() {
        let idx: Vec<usize> = (0..stops.len()).filter(|&i| stops[i].1 == tier).collect();
        let last = k + 1 == tiers.len();
        let part = shortest(cur, &pts, &idx, if last { end } else { None });
        if let Some(&i) = part.last() {
            cur = pts[i];
        }
        order.extend(part);
    }
    let km = path_km(start, &pts, &order, end);
    Route { order, km: round1(km) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round1_like_python() {
        // пары (x, round(x, 1)) посчитаны в Python
        for (x, want) in [
            (0.25, 0.2),
            (0.35, 0.3),
            (0.45, 0.5),
            (1.05, 1.1),
            (0.05, 0.1),
            (0.15, 0.1),
            (2.5, 2.5),
            (12.34, 12.3),
            (12.35, 12.3),
            (12.36, 12.4),
            (0.0, 0.0),
            (1e22, 1e22),
        ] {
            assert_eq!(round1(x), want, "round({x}, 1)");
        }
        assert!(round1(f64::NAN).is_nan());
        assert_eq!(round1(f64::INFINITY), f64::INFINITY);
    }

    #[test]
    fn empty_route() {
        assert_eq!(
            best_order((54.71, 20.51), &[]),
            Route {
                order: vec![],
                km: 0.0
            }
        );
    }

    #[test]
    fn urgent_goes_first_even_if_far() {
        let start = (54.7195, 20.4985);
        let near = (54.7210, 20.5000);
        let far = (54.6500, 20.3000);
        let mid = (54.7300, 20.5100);
        let route = plan_route(start, &[(near, 3), (far, 1), (mid, 3)], true);
        assert_eq!(route.order[0], 1, "срочный выезд первым, хоть он и дальше всех");
        assert_eq!(route.order.len(), 3);
        // без срочности — обычный кратчайший путь: сначала ближний
        let plain = plan_route(start, &[(near, 3), (far, 3), (mid, 3)], true);
        assert_ne!(plain.order[0], 1);
        // без возврата путь короче
        assert!(plan_route(start, &[(near, 3), (far, 1), (mid, 3)], false).km < route.km);
        assert_eq!(plan_route(start, &[], true), Route { order: vec![], km: 0.0 });
    }

    #[test]
    fn tiers_keep_their_order() {
        let start = (54.7195, 20.4985);
        let stops = [((54.70, 20.40), 2), ((54.72, 20.50), 3), ((54.75, 20.60), 1), ((54.71, 20.45), 2)];
        let route = plan_route(start, &stops, false);
        let tiers: Vec<u8> = route.order.iter().map(|&i| stops[i].1).collect();
        assert_eq!(tiers, vec![1, 2, 2, 3]);
    }
}
