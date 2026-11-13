//! Register allocation as a timeline: a lane per register or slot, a bar per value spanning its
//! live interval in the lane it was allocated to.

use std::collections::BTreeMap;

use gpui_kit::{component::ActiveTheme as _, prelude::FluentBuilder as _, *};
use purple_garden_inspect::{Function, Location};

use super::{mono, placeholder};
use crate::app::{Target, Workspace};

/// A value's bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bar {
    pub value: u32,
    /// The rows of its definition and last use.
    pub rows: (u32, u32),
}

/// The lanes of `locations` in register order, slots last, each with its bars by start.
#[must_use]
pub fn lanes(
    intervals: &[Option<(u32, u32)>],
    locations: &[Option<Location>],
) -> Vec<(Location, Vec<Bar>)> {
    // registers by their number within their class, gprs before fprs, then slots
    let key = |l: &Location| match l {
        Location::Reg(name) => {
            let digits: String = name.chars().filter(char::is_ascii_digit).collect();
            let class = u8::from(name.starts_with("xmm"));
            (0u8, class, digits.parse::<u32>().unwrap_or(0), name.clone())
        }
        Location::Slot(slot) => (1, 0, u32::from(*slot), String::new()),
    };
    let mut lanes: BTreeMap<_, (Location, Vec<Bar>)> = BTreeMap::new();
    for (value, (interval, location)) in intervals.iter().zip(locations).enumerate() {
        let (Some(rows), Some(location)) = (interval, location) else {
            continue;
        };
        lanes
            .entry(key(location))
            .or_insert_with(|| (location.clone(), Vec::new()))
            .1
            .push(Bar {
                value: value as u32,
                rows: *rows,
            });
    }
    lanes
        .into_values()
        .map(|(l, mut bars)| {
            bars.sort_by_key(|b| b.rows);
            (l, bars)
        })
        .collect()
}

/// How many values are live at every row.
#[must_use]
pub fn pressure(intervals: &[Option<(u32, u32)>]) -> Vec<u32> {
    let end = intervals
        .iter()
        .flatten()
        .map(|&(_, last)| last + 1)
        .max()
        .unwrap_or(0);
    let mut live = vec![0; end as usize];
    for &(def, last) in intervals.iter().flatten() {
        for row in &mut live[def as usize..=last as usize] {
            *row += 1;
        }
    }
    live
}

const LANE: Pixels = px(22.);
const ROW: Pixels = px(16.);
const LABELS: Pixels = px(64.);

fn locations(f: &Function, target: Target) -> Result<&[Option<Location>], String> {
    match target {
        Target::Bytecode if f.bc_locations.is_empty() => {
            Err("Not lowered to bytecode, so no registers were allocated".to_string())
        }
        Target::Bytecode => Ok(&f.bc_locations),
        Target::X86 => f
            .x86
            .as_ref()
            .map(|n| n.locations.as_slice())
            .map_err(|reason| format!("Not compiled to x86-64: {reason}")),
    }
}

pub fn render(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let functions = ws.shown();
    if functions.is_empty() {
        return placeholder("No function to show", cx).into_any_element();
    }
    let target = ws.target;
    let toggle = div()
        .flex()
        .gap_1()
        .children([Target::Bytecode, Target::X86].map(|t| {
            let selected = t == target;
            div()
                .id(t.label())
                .px_2()
                .py(px(2.))
                .rounded_sm()
                .cursor_pointer()
                .text_xs()
                .when(selected, |d| d.bg(cx.theme().secondary_active))
                .hover(|d| d.bg(cx.theme().secondary_hover))
                .child(t.label())
                .on_click(cx.listener(move |ws, _, _, cx| ws.select_target(t, cx)))
        }));
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .px_3()
        .py_1()
        .border_b_1()
        .border_color(cx.theme().border)
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child("a lane per register and stack slot, a bar from a value's definition to its last use, live values on top")
        .child(toggle);

    let muted = cx.theme().muted_foreground;
    let mut body = div()
        .id("registers")
        .size_full()
        .overflow_scroll()
        .font(mono(cx))
        .p_2();
    for f in functions {
        body = body.child(
            div()
                .pt_2()
                .pb_1()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("f{} <{}>", f.id, f.name)),
        );
        body = match locations(f, target) {
            Err(reason) => body.child(div().pb_2().text_xs().text_color(muted).child(reason)),
            Ok(locations) => body.child(timeline(ws, f, locations, cx)),
        };
    }
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(header)
        .child(div().flex_1().min_h_0().child(body))
        .into_any_element()
}

fn timeline(
    ws: &Workspace,
    f: &Function,
    locations: &[Option<Location>],
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let theme = cx.theme();
    let lanes = lanes(&f.intervals, locations);
    let pressure = pressure(&f.intervals);
    let rows = pressure.len() as f32;
    let max_pressure = pressure.iter().copied().max().unwrap_or(1).max(1) as f32;
    let palette = [
        theme.blue,
        theme.green,
        theme.magenta,
        theme.cyan,
        theme.yellow,
        theme.red,
    ];
    let hovered_row = ws
        .links()
        .hovered
        .filter(|(func, _)| *func == f.id)
        .map(|(_, row)| row);
    let blocks: Vec<(u32, u32)> = f
        .final_ir()
        .rows
        .iter()
        .filter(|r| r.indent == 1)
        .filter_map(|r| Some((r.pos?, r.block?)))
        .collect();

    let width = LABELS + ROW * rows + px(24.);
    let chart_h = px(36.);
    let height = chart_h + px(18.) + LANE * lanes.len() as f32 + px(12.);
    let mut canvas = div().relative().w(width).h(height);

    // pressure histogram
    for (row, &live) in pressure.iter().enumerate() {
        let h = chart_h * (live as f32 / max_pressure);
        canvas = canvas.child(
            div()
                .absolute()
                .left(LABELS + ROW * row as f32 + px(1.))
                .top(chart_h - h)
                .w(ROW - px(2.))
                .h(h)
                .bg(theme.blue.opacity(0.35)),
        );
    }
    // block boundaries
    let top = chart_h + px(18.);
    for &(pos, block) in &blocks {
        canvas = canvas
            .child(
                div()
                    .absolute()
                    .left(LABELS + ROW * pos as f32)
                    .top(chart_h + px(2.))
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("b{block}")),
            )
            .child(
                div()
                    .absolute()
                    .left(LABELS + ROW * pos as f32)
                    .top(top)
                    .w(px(1.))
                    .h(LANE * lanes.len() as f32)
                    .bg(theme.border),
            );
    }
    if let Some(row) = hovered_row {
        canvas = canvas.child(
            div()
                .absolute()
                .left(LABELS + ROW * row as f32)
                .top(px(0.))
                .w(ROW)
                .h(height)
                .bg(theme.list_hover.opacity(0.6)),
        );
    }
    let workspace = cx.entity().downgrade();
    for (lane, (location, bars)) in lanes.iter().enumerate() {
        let y = top + LANE * lane as f32;
        canvas = canvas.child(
            div()
                .absolute()
                .left(px(8.))
                .top(y + px(3.))
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(location.to_string()),
        );
        for bar in bars {
            let (def, last) = bar.rows;
            let color = palette[bar.value as usize % palette.len()];
            let hovered = hovered_row.is_some_and(|r| r >= def && r <= last);
            let workspace = workspace.clone();
            let def_row = (f.id, def);
            // from the middle of the defining row to the middle of the last use: a register freed
            // by a value's last use is taken by the value defined on that very row
            let (left, width) = if def == last {
                (ROW * def as f32 + ROW / 4., ROW / 2.)
            } else {
                (ROW * def as f32 + ROW / 2., ROW * (last - def) as f32)
            };
            canvas = canvas.child(
                div()
                    .id(SharedString::from(format!("bar-{}-{}", f.id, bar.value)))
                    .absolute()
                    .left(LABELS + left + px(1.))
                    .top(y + px(2.))
                    .w(width - px(2.))
                    .h(LANE - px(4.))
                    .rounded_sm()
                    .bg(color.opacity(if hovered { 0.55 } else { 0.28 }))
                    .border_1()
                    .border_color(color.opacity(0.8))
                    .overflow_hidden()
                    .px_1()
                    .text_xs()
                    .text_color(theme.foreground)
                    .child(format!("%v{}", bar.value))
                    .on_hover(move |h, _, cx| {
                        if let Some(workspace) = workspace.upgrade() {
                            workspace.update(cx, |ws, cx| ws.hover_row(Some(def_row), *h, cx));
                        }
                    }),
            );
        }
    }
    canvas
}

#[cfg(test)]
mod tests {
    use purple_garden_inspect::Location;

    use super::{Bar, lanes, pressure};

    fn reg(name: &str) -> Option<Location> {
        Some(Location::Reg(name.to_string()))
    }

    #[test]
    fn lanes_order_registers_numerically_then_slots() {
        let intervals = [
            Some((0, 2)),
            Some((1, 4)),
            None,
            Some((3, 5)),
            Some((2, 2)),
            Some((0, 1)),
        ];
        let locations = [
            reg("r10"),
            reg("r2"),
            reg("r3"),
            Some(Location::Slot(0)),
            reg("r2"),
            reg("xmm1"),
        ];
        let lanes = lanes(&intervals, &locations);
        let names: Vec<String> = lanes.iter().map(|(l, _)| l.to_string()).collect();
        assert_eq!(
            names,
            ["r2", "r10", "xmm1", "s0"],
            "r3 holds a value without interval"
        );
        assert_eq!(
            lanes[0].1,
            [
                Bar {
                    value: 1,
                    rows: (1, 4)
                },
                Bar {
                    value: 4,
                    rows: (2, 2)
                }
            ]
        );
    }

    #[test]
    fn x86_registers_sort_by_name_without_digits() {
        let intervals = [Some((0, 1)), Some((0, 1)), Some((0, 1))];
        let locations = [reg("rsi"), reg("r8"), reg("rax")];
        let names: Vec<String> = lanes(&intervals, &locations)
            .iter()
            .map(|(l, _)| l.to_string())
            .collect();
        assert_eq!(names, ["rax", "rsi", "r8"]);
    }

    #[test]
    fn pressure_counts_overlapping_intervals() {
        assert_eq!(
            pressure(&[Some((0, 2)), None, Some((1, 1)), Some((2, 3))]),
            [1, 2, 2, 1]
        );
        assert!(pressure(&[]).is_empty());
        assert!(pressure(&[None]).is_empty());
    }
}
