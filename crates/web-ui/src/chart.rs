//! Графики. Правила: один ряд — один цвет, сетка тонкая и сплошная, значение читается и без наведения
//! (подписи осей и таблица под графиком), наведение показывает точные числа.
use crate::format;
use leptos::ev;
use leptos::html;
use leptos::prelude::*;

/// Точка ряда: подпись (день или месяц), значение и, если есть, значение для сравнения (прошлый период).
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub label: String,
    pub value: f64,
    pub before: Option<f64>,
}

/// Ширина блока в пикселях: график рисуется в настоящих пикселях, чтобы подписи не растягивались.
fn use_width(el: NodeRef<html::Div>, fallback: f64) -> ReadSignal<f64> {
    let (width, set_width) = signal(fallback);
    let measure = move || {
        if let Some(e) = el.get_untracked() {
            let w = e.get_bounding_client_rect().width();
            if w > 0.0 {
                set_width.set(w.round());
            }
        }
    };
    Effect::new(move |_| {
        el.track();
        measure();
    });
    let handle = window_event_listener(ev::resize, move |_| measure());
    on_cleanup(move || handle.remove());
    width
}

/// Шаг и число делений оси: шаг — «круглое» число, делений не больше пяти, верх оси не ниже наибольшего значения.
/// Подписи всегда целые: при наибольшем 10 это 0, 2, 4, 6, 8, 10, а не 0, 2.5, 5…
fn axis_steps(max: f64) -> (f64, u32) {
    let max = max.max(4.0);
    let step = [1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0, 250.0, 500.0, 1000.0, 2000.0, 2500.0, 5000.0, 10000.0]
        .into_iter()
        .find(|s| (max / s).ceil() <= 5.0)
        .unwrap_or(20000.0);
    (step, (max / step).ceil() as u32)
}

fn fmt_value(v: f64) -> String {
    format::number(v.round() as i64)
}

/// Таблица под графиком: те же числа без наведения.
#[component]
fn ChartTable(points: Signal<Vec<Point>>, #[prop(into)] label_now: String, #[prop(into)] label_before: String) -> impl IntoView {
    let has_before = move || points.with(|p| p.iter().any(|x| x.before.is_some()));
    view! {
        <details class="chart__table">
            <summary>"Показать таблицей"</summary>
            <table class="table">
                <thead><tr><th>"Период"</th><th class="r">{label_now}</th>{move || has_before().then(|| view! { <th class="r">{label_before.clone()}</th> })}</tr></thead>
                <tbody>
                    {move || points.get().into_iter().map(|p| view! {
                        <tr><td>{p.label}</td><td class="r">{fmt_value(p.value)}</td>{p.before.map(|b| view! { <td class="r">{fmt_value(b)}</td> })}</tr>
                    }).collect_view()}
                </tbody>
            </table>
        </details>
    }
}

/// Линия по дням с заливкой; прошлый период — приглушённым пунктиром. Наведение показывает оба числа.
///
/// `label_now` и `label_before` — подписи рядов в подсказке и таблице («в этом году», «год назад»).
#[component]
pub fn LineChart(
    #[prop(into)] points: Signal<Vec<Point>>,
    #[prop(into)] label_now: String,
    #[prop(optional, into)] label_before: String,
    #[prop(default = 260.0)] height: f64,
) -> impl IntoView {
    let root = NodeRef::<html::Div>::new();
    let width = use_width(root, 760.0);
    let (hover, set_hover) = signal(None::<usize>);
    const L: f64 = 34.0;
    const R: f64 = 8.0;
    const T: f64 = 8.0;
    const B: f64 = 24.0;
    let axis = Memo::new(move |_| points.with(|p| axis_steps(p.iter().flat_map(|x| [x.value, x.before.unwrap_or(0.0)]).fold(0.0, f64::max))));
    let max = Memo::new(move |_| { let (step, n) = axis.get(); step * n as f64 });
    let n = move || points.with(|p| p.len());
    let x = move |i: usize| {
        let n = n().max(2);
        L + i as f64 * (width.get() - L - R) / (n - 1) as f64
    };
    let y = move |v: f64| T + (height - T - B) * (1.0 - v / max.get());
    let path = move |before: bool| {
        points.with(|p| {
            p.iter()
                .enumerate()
                .filter_map(|(i, pt)| if before { pt.before.map(|v| (i, v)) } else { Some((i, pt.value)) })
                .enumerate()
                .map(|(k, (i, v))| format!("{}{:.1} {:.1}", if k == 0 { "M" } else { "L" }, x(i), y(v)))
                .collect::<Vec<_>>()
                .join(" ")
        })
    };
    let area = move || {
        let n = n();
        if n < 2 {
            return String::new();
        }
        format!("{} L{:.1} {:.1} L{:.1} {:.1} Z", path(false), x(n - 1), y(0.0), x(0), y(0.0))
    };
    let on_move = move |e: web_sys::PointerEvent| {
        let Some(el) = root.get_untracked() else { return };
        let n = n();
        if n < 2 {
            return;
        }
        let px = e.client_x() as f64 - el.get_bounding_client_rect().left();
        let i = ((px - L) / ((width.get_untracked() - L - R) / (n - 1) as f64)).round();
        set_hover.set(Some((i.max(0.0) as usize).min(n - 1)));
    };
    let shown = move || hover.get().or_else(|| n().checked_sub(1));
    let label_now_tip = label_now.clone();
    let label_before_tip = label_before.clone();
    view! {
        <div class="chart" node_ref=root>
            <svg viewBox=move || format!("0 0 {} {}", width.get(), height) height=height role="img"
                on:pointermove=on_move on:pointerleave=move |_| set_hover.set(None)>
                <g class="chart__grid">
                    {move || { let (step, n) = axis.get(); (0..=n).map(|k| { let v = step * k as f64; view! { <line x1=L x2=move || width.get() - R y1=y(v) y2=y(v)/> } }).collect_view() }}
                </g>
                <g class="chart__axis">
                    {move || { let (step, n) = axis.get(); (0..=n).map(|k| { let v = step * k as f64; view! { <text x=L - 8.0 y=y(v) + 4.0 text-anchor="end">{fmt_value(v)}</text> } }).collect_view() }}
                    {move || {
                        let n = n();
                        let every = ((n as f64) / (width.get() / 120.0).max(3.0)).ceil().max(1.0) as usize;
                        points.get().into_iter().enumerate().filter(|(i, _)| i % every == 0 || *i + 1 == n).filter(|(i, _)| *i + 1 == n || n - 1 - i > every / 2).map(|(i, p)| {
                            let anchor = if i == 0 { "start" } else if i + 1 == n { "end" } else { "middle" };
                            view! { <text x=x(i) y=height - 6.0 text-anchor=anchor>{p.label}</text> }
                        }).collect_view()
                    }}
                </g>
                <path class="chart__area" d=area/>
                <path class="chart__line chart__line--muted" d=move || path(true)/>
                <path class="chart__line" d=move || path(false)/>
                {move || hover.get().map(|i| view! { <line class="chart__cross" x1=x(i) x2=x(i) y1=T y2=height - B/> })}
                {move || shown().and_then(|i| points.with(|p| p.get(i).map(|pt| pt.value)).map(|v| view! { <circle class="chart__end" r="5" cx=x(i) cy=y(v)/> }))}
            </svg>
            {move || hover.get().and_then(|i| points.with(|p| p.get(i).cloned()).map(|pt| {
                let left = (x(i) + 12.0).min(width.get() - 180.0).max(0.0);
                view! {
                    <div class="tip" style=format!("left:{left:.0}px; top:8px; opacity:1")>
                        <div class="tip__date">{pt.label}</div>
                        <div class="tip__row"><i></i><b>{fmt_value(pt.value)}</b><span>{label_now_tip.clone()}</span></div>
                        {pt.before.map(|b| view! { <div class="tip__row"><i class="muted"></i><b>{fmt_value(b)}</b><span>{label_before_tip.clone()}</span></div> })}
                    </div>
                }
            }))}
            <ChartTable points=points label_now=label_now label_before=label_before/>
        </div>
    }
}

/// Столбцы по месяцам (обращения по дому или по компании за два года). Один цвет, наведение показывает число.
/// Подписи месяцев — через один-два, чтобы не слипались; последний месяц обычно неполный — об этом пишет экран.
#[component]
pub fn BarChart(
    #[prop(into)] points: Signal<Vec<Point>>,
    #[prop(into)] label_now: String,
    #[prop(default = 200.0)] height: f64,
    /// Примечание сразу под столбцами: «Последний столбец — неполный месяц…».
    #[prop(optional, into)] note: MaybeProp<String>,
) -> impl IntoView {
    let root = NodeRef::<html::Div>::new();
    let width = use_width(root, 760.0);
    let (hover, set_hover) = signal(None::<usize>);
    const L: f64 = 34.0;
    const R: f64 = 8.0;
    const T: f64 = 8.0;
    const B: f64 = 24.0;
    let axis = Memo::new(move |_| points.with(|p| axis_steps(p.iter().map(|x| x.value).fold(0.0, f64::max))));
    let max = Memo::new(move |_| { let (step, n) = axis.get(); step * n as f64 });
    let n = move || points.with(|p| p.len()).max(1);
    let band = move || (width.get() - L - R) / n() as f64;
    let bar_w = move || (band() - 2.0).clamp(2.0, 24.0);
    let x = move |i: usize| L + band() * (i as f64 + 0.5);
    let y = move |v: f64| T + (height - T - B) * (1.0 - v / max.get());
    // столбец со скруглённым верхом и прямым основанием
    let bar = move |i: usize, v: f64| {
        let (w, x0, y0, base) = (bar_w(), x(i) - bar_w() / 2.0, y(v), y(0.0));
        let r = 4.0f64.min(w / 2.0).min((base - y0).max(0.0));
        format!("M{x0:.1} {base:.1} V{:.1} Q{x0:.1} {y0:.1} {:.1} {y0:.1} H{:.1} Q{:.1} {y0:.1} {:.1} {:.1} V{base:.1} Z", y0 + r, x0 + r, x0 + w - r, x0 + w, x0 + w, y0 + r)
    };
    let label_tip = label_now.clone();
    view! {
        <div class="chart" node_ref=root>
            <svg viewBox=move || format!("0 0 {} {}", width.get(), height) height=height role="img" on:pointerleave=move |_| set_hover.set(None)>
                <g class="chart__grid">
                    {move || { let (step, n) = axis.get(); (0..=n).map(|k| { let v = step * k as f64; view! { <line x1=L x2=move || width.get() - R y1=y(v) y2=y(v)/> } }).collect_view() }}
                </g>
                <g class="chart__axis">
                    {move || { let (step, n) = axis.get(); (0..=n).map(|k| { let v = step * k as f64; view! { <text x=L - 8.0 y=y(v) + 4.0 text-anchor="end">{fmt_value(v)}</text> } }).collect_view() }}
                    {move || {
                        let every = (70.0 / band()).ceil().max(1.0) as usize;
                        points.get().into_iter().enumerate().filter(|(i, _)| i % every == 0).map(|(i, p)| view! { <text x=x(i) y=height - 6.0 text-anchor="middle">{p.label}</text> }).collect_view()
                    }}
                </g>
                {move || points.get().into_iter().enumerate().map(|(i, p)| view! {
                    <g on:pointerenter=move |_| set_hover.set(Some(i))>
                        <rect x=x(i) - band() / 2.0 y=T width=band() height=height - T - B fill="transparent"/>
                        {(p.value > 0.0).then(|| view! { <path class="chart__bar" class:chart__bar--on=move || hover.get() == Some(i) d=bar(i, p.value)/> })}
                    </g>
                }).collect_view()}
            </svg>
            {move || hover.get().and_then(|i| points.with(|p| p.get(i).cloned()).map(|pt| {
                let left = (x(i) + 12.0).min(width.get() - 170.0).max(0.0);
                view! {
                    <div class="tip" style=format!("left:{left:.0}px; top:8px; opacity:1")>
                        <div class="tip__date">{pt.label}</div>
                        <div class="tip__row"><i></i><b>{fmt_value(pt.value)}</b><span>{label_tip.clone()}</span></div>
                    </div>
                }
            }))}
            {move || note.get().map(|n| view! { <p class="chart__note">{n}</p> })}
            <ChartTable points=points label_now=label_now label_before=String::new()/>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::axis_steps;

    #[test]
    fn axis_labels_are_whole_numbers() {
        assert_eq!(axis_steps(0.0), (1.0, 4));
        assert_eq!(axis_steps(10.0), (2.0, 5));
        assert_eq!(axis_steps(15.0), (5.0, 3));
        assert_eq!(axis_steps(59.0), (20.0, 3));
        assert_eq!(axis_steps(100.0), (20.0, 5));
        assert_eq!(axis_steps(101.0), (25.0, 5));
    }
}
