//! The IR of the shown functions after the selected pass, diffed against the IR before it.

use std::rc::Rc;

use gpui_kit::{component::ActiveTheme as _, prelude::FluentBuilder as _, *};
use purple_garden_inspect::{Function, IrRow};
use similar::{Algorithm, DiffOp, capture_diff_slices};

use super::{Line, Tone, listing, mono, placeholder};
use crate::app::Workspace;

fn line(func: u32, row: &IrRow, tone: Tone) -> Line {
    let indent = "  ".repeat(row.indent as usize);
    let text = format!("{indent}{}", row.text);
    let highlights = purple_garden_ir::highlight_row(&row.text)
        .into_iter()
        .map(|(r, c)| (r.start + indent.len()..r.end + indent.len(), c))
        .collect();
    let tone = match tone {
        Tone::Normal if row.indent <= 1 && row.pos.is_some() => Tone::Label,
        tone => tone,
    };
    Line {
        gutter: row.pos.map(|p| p.to_string()).unwrap_or_default().into(),
        text: text.into(),
        highlights,
        row: row
            .pos
            .filter(|_| tone != Tone::Removed)
            .map(|pos| (func, pos)),
        tone,
    }
}

/// The rows after `pass`, with the rows it removed in between, marked.
#[must_use]
pub fn diffed(f: &Function, pass: usize) -> Vec<Line> {
    let new = &f.ir_at(pass).rows;
    if pass == 0 || f.snapshots[pass].ir.is_none() {
        return new.iter().map(|r| line(f.id, r, Tone::Normal)).collect();
    }
    let old = &f.ir_at(pass - 1).rows;
    let texts = |rows: &[IrRow]| rows.iter().map(|r| r.text.clone()).collect::<Vec<_>>();
    let (old_texts, new_texts) = (texts(old), texts(new));
    let mut out = Vec::with_capacity(new.len());
    for op in capture_diff_slices(Algorithm::Myers, &old_texts, &new_texts) {
        match op {
            DiffOp::Equal { new_index, len, .. } => {
                out.extend(
                    new[new_index..new_index + len]
                        .iter()
                        .map(|r| line(f.id, r, Tone::Normal)),
                );
            }
            DiffOp::Delete {
                old_index, old_len, ..
            } => out.extend(
                old[old_index..old_index + old_len]
                    .iter()
                    .map(|r| line(f.id, r, Tone::Removed)),
            ),
            DiffOp::Insert {
                new_index, new_len, ..
            } => out.extend(
                new[new_index..new_index + new_len]
                    .iter()
                    .map(|r| line(f.id, r, Tone::Added)),
            ),
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                out.extend(
                    old[old_index..old_index + old_len]
                        .iter()
                        .map(|r| line(f.id, r, Tone::Removed)),
                );
                out.extend(
                    new[new_index..new_index + new_len]
                        .iter()
                        .map(|r| line(f.id, r, Tone::Added)),
                );
            }
        }
    }
    out
}

/// The passes of `functions`, those that changed one stand out, clicking one selects it.
pub fn passes(
    functions: &[&Function],
    selected: usize,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let snapshots = &functions[0].snapshots;
    let theme = cx.theme();
    let (fg, muted, active) = (theme.foreground, theme.muted_foreground, theme.list_active);
    div()
        .id("passes")
        .flex_none()
        .w(px(190.))
        .h_full()
        .overflow_y_scroll()
        .border_r_1()
        .border_color(theme.border)
        .py_1()
        .font(mono(cx))
        .text_xs()
        .children(snapshots.iter().enumerate().map(|(ix, snapshot)| {
            let changed = ix == 0
                || functions
                    .iter()
                    .any(|f| f.snapshots.get(ix).is_some_and(|s| s.ir.is_some()));
            div()
                .id(ix)
                .px_3()
                .py(px(3.))
                .flex()
                .justify_between()
                .cursor_pointer()
                .when(ix == selected, |d| d.bg(active))
                .hover(|d| d.bg(active.opacity(0.6)))
                .text_color(if changed { fg } else { muted })
                .when(changed, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(snapshot.pass.clone())
                .child(if changed && ix > 0 { "●" } else { "" })
                .on_click(cx.listener(move |ws, _, _, cx| ws.select_pass(ix, cx)))
        }))
}

pub fn render(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let functions = ws.shown();
    let Some(first) = functions.first() else {
        return placeholder("No function to show", cx).into_any_element();
    };
    let pass = ws.pass(first);
    let mut lines = Vec::new();
    for f in &functions {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.extend(diffed(f, pass.min(f.snapshots.len() - 1)));
    }
    div()
        .size_full()
        .flex()
        .child(passes(&functions, pass, cx))
        .child(div().flex_1().h_full().child(listing(
            "ir",
            Rc::new(lines),
            ws.links(),
            &ws.scroll.ir,
            cx,
        )))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use purple_garden_shared::config::Config;

    use super::{Tone, diffed};

    #[test]
    fn diffs_mark_what_a_pass_changed() {
        let i = purple_garden_inspect::inspect(
            b"fn f(a:Int) Int { a + 2 * 3 }\nfn g(a:Int) Int { match { a == 0 { 0 } { f(a) + g(a - 1) } } }\ng(4)",
            &Config::default(),
        );
        let g = i.functions.iter().find(|f| f.name == "g").unwrap();
        let mut seen_change = false;
        for pass in 0..g.snapshots.len() {
            let lines = diffed(g, pass);
            let kept = lines.iter().filter(|l| l.tone != Tone::Removed).count();
            assert_eq!(
                kept,
                g.ir_at(pass).rows.len(),
                "pass {pass} keeps every row"
            );
            let changed = lines
                .iter()
                .any(|l| matches!(l.tone, Tone::Added | Tone::Removed));
            if pass == 0 || g.snapshots[pass].ir.is_none() {
                assert!(!changed, "pass {pass} changed nothing");
            }
            seen_change |= changed;
            assert!(
                lines
                    .iter()
                    .filter(|l| l.tone == Tone::Removed)
                    .all(|l| l.row.is_none()),
                "removed rows link nowhere"
            );
        }
        assert!(seen_change, "inlining f into g shows up");
    }
}
