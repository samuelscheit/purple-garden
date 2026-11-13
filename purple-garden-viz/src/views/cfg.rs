//! The control flow graphs of the shown functions after the selected pass, laid out like
//! SpiderMonkey's iongraph: loops indented under their headers, back edges in their own channel.
//! Functions sit side by side, dashed call edges lead from a calling block to its callee.

use std::{collections::HashMap, rc::Rc};

use gpui_kit::{component::ActiveTheme as _, prelude::FluentBuilder as _, *};
use ion_layout::core::{EdgeKind, NodeSpec, layout as ion_layout};
use purple_garden_inspect::Ir;

use super::{mono, placeholder};
use crate::{app::Workspace, highlight::styled};

const PAD: f32 = 8.;
const LINE: f32 = 16.;
const FONT: f32 = 11.;
/// Where the graph starts, below the zoom toolbar.
const TOP: Pixels = px(52.);
/// Height of a function's title above its graph.
const TITLE: f32 = 28.;
/// Space between the graphs of two functions.
const GAP: f32 = 96.;

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// The function the block is part of.
    pub func: u32,
    pub block: u32,
    /// Top left corner.
    pub origin: (f32, f32),
    pub size: (f32, f32),
    /// Indices into [`Ir::rows`] of the block's first and last row.
    pub rows: (usize, usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// A cubic bezier chain, `3k + 1` points.
    pub points: Vec<(f32, f32)>,
    pub tip: (f32, f32),
    /// A loop's back edge.
    pub back: bool,
    /// From a calling block to the function it calls.
    pub call: bool,
}

/// The name of a function above its graph.
#[derive(Debug, Clone, PartialEq)]
pub struct Title {
    pub func: u32,
    pub text: String,
    pub origin: (f32, f32),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub titles: Vec<Title>,
    pub size: (f32, f32),
}

/// Lays out `functions` (id, name and IR) next to each other, every one under its title, with an
/// edge from every calling block to the entry block of the function it calls.
#[must_use]
pub fn program(functions: &[(u32, &str, &Ir)], char_width: f32) -> Layout {
    let mut out = Layout::default();
    let mut x = 0f32;
    let mut height = 0f32;
    // where a call into the function arrives: the top of its entry block
    let mut entries: HashMap<u32, (f32, f32)> = HashMap::new();
    let mut calls: Vec<((f32, f32), u32)> = Vec::new();
    for &(func, name, ir) in functions {
        let mut l = layout(ir, char_width);
        let text = format!("f{func} <{name}>");
        let width = l.size.0.max(text.chars().count() as f32 * char_width);
        let shift = |p: &mut (f32, f32)| {
            p.0 += x;
            p.1 += TITLE;
        };
        for node in &mut l.nodes {
            node.func = func;
            shift(&mut node.origin);
            let block = ir.blocks.iter().find(|b| b.id == node.block);
            for &callee in block.iter().flat_map(|b| &b.calls) {
                let (ox, oy) = node.origin;
                calls.push(((ox + node.size.0, oy + node.size.1 / 2.), callee));
            }
        }
        for edge in &mut l.edges {
            edge.points.iter_mut().for_each(shift);
            shift(&mut edge.tip);
        }
        if let Some(entry) = l.nodes.first() {
            entries.insert(func, (entry.origin.0 + entry.size.0 / 2., entry.origin.1));
        }
        out.titles.push(Title {
            func,
            text,
            origin: (x, 0.),
        });
        out.nodes.extend(l.nodes);
        out.edges.extend(l.edges);
        height = height.max(TITLE + l.size.1);
        x += width + GAP;
    }
    for (from, callee) in calls {
        let Some(&to) = entries.get(&callee) else {
            continue;
        };
        // out to the right of the block, into the callee's title from above
        let reach = ((from.0 - to.0).abs() / 3.).clamp(48., 140.);
        out.edges.push(Edge {
            points: vec![
                from,
                (from.0 + reach, from.1),
                (to.0, to.1 - reach),
                (to.0, to.1 - 8.),
            ],
            tip: to,
            back: false,
            call: true,
        });
    }
    out.size = ((x - GAP).max(0.), height);
    out
}

/// Lays out the blocks of `ir`, `char_width` is the advance of the monospace font at [`FONT`].
#[must_use]
pub fn layout(ir: &Ir, char_width: f32) -> Layout {
    let index = |id: u32| ir.blocks.iter().position(|b| b.id == id);
    let specs: Vec<NodeSpec> = ir
        .blocks
        .iter()
        .map(|b| {
            let rows = &ir.rows[b.rows.0..=b.rows.1];
            let chars = rows
                .iter()
                .map(|r| r.text.chars().count() + 2 * r.indent.saturating_sub(1) as usize)
                .max()
                .unwrap_or(0);
            NodeSpec {
                width: f64::from(chars as f32 * char_width + 2. * PAD),
                height: f64::from(rows.len() as f32 * LINE + 2. * PAD),
                ..NodeSpec::default()
            }
        })
        .collect();
    let edges: Vec<(usize, usize)> = ir
        .blocks
        .iter()
        .enumerate()
        .flat_map(|(from, b)| {
            b.succs
                .iter()
                .filter_map(move |&to| Some((from, index(to)?)))
        })
        .collect();
    if specs.is_empty() {
        return Layout::default();
    }
    let result = ion_layout(&specs, &edges);
    let point = |p: &ion_layout::IonPoint| (p.x as f32, p.y as f32);
    Layout {
        nodes: ir
            .blocks
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let (w, h) = result.node_sizes[i];
                let c = point(&result.positions[i]);
                Node {
                    func: 0,
                    block: b.id,
                    origin: (c.0 - w as f32 / 2., c.1 - h as f32 / 2.),
                    size: (w as f32, h as f32),
                    rows: b.rows,
                }
            })
            .collect(),
        edges: result
            .routes
            .iter()
            .zip(&result.edge_kinds)
            .filter(|(_, kind)| **kind != EdgeKind::Invalid)
            .map(|(route, kind)| Edge {
                points: route.points.iter().map(point).collect(),
                tip: point(&route.arrow_tip),
                back: matches!(kind, EdgeKind::Feedback | EdgeKind::SelfLoop),
                call: false,
            })
            .collect(),
        titles: Vec::new(),
        size: (result.width as f32, result.height as f32),
    }
}

/// What a layout was computed for: the function (`None` for all), pass and compile.
pub type LayoutKey = (Option<u32>, usize, u64);

/// Pan and zoom of the graph.
#[derive(Debug, Clone)]
pub struct View {
    pub zoom: f32,
    pub pan: Point<Pixels>,
    /// Where the pointer was when dragging started, and the pan then.
    pub drag: Option<(Point<Pixels>, Point<Pixels>)>,
    /// The layout and what it was computed for: the function (`None` for all), pass and
    /// compile.
    pub cache: Option<(LayoutKey, Rc<Layout>)>,
    /// The size of the pane, recorded while painting.
    pub viewport: Rc<std::cell::Cell<Size<Pixels>>>,
    /// Fit the graph once the pane's size is known.
    pub pending_fit: bool,
}

impl View {
    /// Zoom and pan so `layout` fits the pane, never zooming in past 100%.
    pub fn fit(&mut self, layout: &Layout) {
        let viewport = self.viewport.get();
        let (w, h) = layout.size;
        let margin = 48.;
        if viewport.width <= px(margin) || w <= 0. || h <= 0. {
            return;
        }
        let zoom = (f32::from(viewport.width) - margin) / w;
        let zoom = zoom
            .min((f32::from(viewport.height - TOP) - margin) / h)
            .clamp(0.2, 1.);
        self.zoom = zoom;
        self.pan = point(((viewport.width - px(w * zoom)) / 2.).max(px(24.)), TOP);
    }
}

impl Default for View {
    fn default() -> Self {
        Self {
            zoom: 1.,
            pan: point(px(24.), TOP),
            drag: None,
            cache: None,
            viewport: Rc::default(),
            pending_fit: false,
        }
    }
}

fn char_width(window: &Window, cx: &App) -> f32 {
    let text = window.text_system();
    let font_id = text.resolve_font(&mono(cx));
    text.advance(font_id, px(FONT), 'm')
        .map_or(FONT * 0.6, |s| f32::from(s.width))
}

pub fn render(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let functions = ws.shown();
    let Some(first) = functions.first() else {
        return placeholder("No function to show", cx).into_any_element();
    };
    let pass = ws.pass(first);
    let pass_name = first.snapshots[pass].pass.clone();
    let key = ((!ws.all).then_some(first.id), pass, ws.generation);
    // the IR of every shown function at the pass, by function id
    let irs: HashMap<u32, (String, Ir)> = functions
        .iter()
        .map(|f| {
            let ir = f.ir_at(pass.min(f.snapshots.len() - 1)).clone();
            (f.id, (f.name.clone(), ir))
        })
        .collect();
    let order: Vec<u32> = functions.iter().map(|f| f.id).collect();
    let layout = match &ws.cfg.cache {
        Some((k, layout)) if *k == key => layout.clone(),
        cached => {
            let other_function = cached.as_ref().is_none_or(|(k, _)| k.0 != key.0);
            let shown: Vec<(u32, &str, &Ir)> = order
                .iter()
                .map(|id| (*id, irs[id].0.as_str(), &irs[id].1))
                .collect();
            let layout = Rc::new(program(&shown, char_width(window, cx)));
            ws.cfg.cache = Some((key, layout.clone()));
            ws.cfg.pending_fit |= other_function;
            layout
        }
    };
    if ws.cfg.pending_fit && ws.cfg.viewport.get().width > px(0.) {
        ws.cfg.pending_fit = false;
        ws.cfg.fit(&layout);
    }
    let (zoom, pan) = (ws.cfg.zoom, ws.cfg.pan);
    let theme = cx.theme();
    let (fg, muted, border, bg, header_bg) = (
        theme.foreground,
        theme.muted_foreground,
        theme.border,
        theme.background,
        theme.secondary,
    );
    let (edge_color, back_color, hover_bg) =
        (theme.muted_foreground, theme.magenta, theme.list_hover);
    let hovered = ws.links().hovered;
    let active = ws.links().active;
    let at = move |(x, y): (f32, f32)| point(px(x * zoom) + pan.x, px(y * zoom) + pan.y);

    let edges = layout.edges.clone();
    let viewport = ws.cfg.viewport.clone();
    let graph = canvas(
        move |bounds, window, _| {
            if viewport.replace(bounds.size) != bounds.size {
                // a fit waiting for the pane's size can happen now
                window.refresh();
            }
        },
        move |bounds, _, window, _| {
            let shift = |p: (f32, f32)| at(p) + bounds.origin;
            for edge in &edges {
                let color = if edge.back || edge.call {
                    back_color
                } else {
                    edge_color
                };
                let mut path = PathBuilder::stroke(px((1.25 * zoom).max(0.75)));
                if edge.call {
                    path = path.dash_array(&[px(5. * zoom), px(4. * zoom)]);
                }
                path.move_to(shift(edge.points[0]));
                for c in edge.points[1..].as_chunks::<3>().0 {
                    path.cubic_bezier_to(shift(c[2]), shift(c[0]), shift(c[1]));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
                // the arrow head, from the end of the curve to the tip
                let end = edge.points[edge.points.len() - 1];
                let (dx, dy) = (edge.tip.0 - end.0, edge.tip.1 - end.1);
                let len = (dx * dx + dy * dy).sqrt().max(0.001);
                let (ux, uy) = (dx / len, dy / len);
                let half = 4.;
                let base = (edge.tip.0 - ux * 8., edge.tip.1 - uy * 8.);
                let mut arrow = PathBuilder::fill();
                arrow.add_polygon(
                    &[
                        shift(edge.tip),
                        shift((base.0 - uy * half, base.1 + ux * half)),
                        shift((base.0 + uy * half, base.1 - ux * half)),
                    ],
                    true,
                );
                if let Ok(arrow) = arrow.build() {
                    window.paint_path(arrow, color);
                }
            }
        },
    )
    .absolute()
    .size_full();

    let workspace = cx.entity().downgrade();
    let titles = layout.titles.iter().map(|title| {
        let origin = at(title.origin);
        div()
            .absolute()
            .left(origin.x)
            .top(origin.y)
            .text_size(px(13. * zoom))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(fg)
            .whitespace_nowrap()
            .child(title.text.clone())
    });
    let titles: Vec<_> = titles.collect();
    let nodes = layout.nodes.iter().map(|node| {
        let ir = &irs[&node.func].1;
        let rows = &ir.rows[node.rows.0..=node.rows.1];
        let origin = at(node.origin);
        div()
            .absolute()
            .left(origin.x)
            .top(origin.y)
            .w(px(node.size.0 * zoom))
            .h(px(node.size.1 * zoom))
            .rounded(px(4. * zoom))
            .border_1()
            .border_color(border)
            .bg(bg)
            .overflow_hidden()
            .py(px(PAD * zoom))
            .text_size(px(FONT * zoom))
            .line_height(px(LINE * zoom))
            .children(rows.iter().enumerate().map(|(i, row)| {
                let indent = "  ".repeat(row.indent.saturating_sub(1) as usize);
                let text = format!("{indent}{}", row.text);
                let highlights: Vec<_> = purple_garden_ir::highlight_row(&row.text)
                    .into_iter()
                    .map(|(r, c)| (r.start + indent.len()..r.end + indent.len(), c))
                    .collect();
                let pos = row.pos.map(|pos| (node.func, pos));
                let workspace = workspace.clone();
                let is_hovered = pos.is_some() && pos == hovered;
                let is_active = pos.is_some_and(|p| active.contains(&p));
                div()
                    .id(SharedString::from(format!(
                        "cfg-{}-{}-{i}",
                        node.func, node.block
                    )))
                    .px(px(PAD * zoom))
                    .whitespace_nowrap()
                    .when(i == 0, |d| d.bg(header_bg))
                    .when(is_active, |d| d.bg(hover_bg.opacity(0.5)))
                    .when(is_hovered, |d| d.bg(hover_bg))
                    .text_color(fg)
                    .child(StyledText::new(text).with_highlights(styled(&highlights, cx)))
                    .on_hover(move |h, _, cx| {
                        if let Some(workspace) = workspace.upgrade() {
                            workspace.update(cx, |ws, cx| ws.hover_row(pos, *h, cx));
                        }
                    })
            }))
    });
    let nodes: Vec<_> = nodes.collect();

    let fit_layout = layout.clone();
    let fit = div()
        .id("zoom-fit")
        .px_2()
        .rounded_sm()
        .cursor_pointer()
        .hover(|d| d.bg(hover_bg))
        .child("fit")
        .on_click(cx.listener(move |ws, _, _, cx| {
            ws.cfg.fit(&fit_layout);
            cx.notify();
        }));
    let zoom_button = |id: &'static str, label: &'static str, factor: Option<f32>| {
        div()
            .id(id)
            .px_2()
            .rounded_sm()
            .cursor_pointer()
            .hover(|d| d.bg(hover_bg))
            .child(label)
            .on_click(cx.listener(move |ws, _, _, cx| {
                match factor {
                    Some(f) => ws.cfg.zoom = (ws.cfg.zoom * f).clamp(0.2, 4.),
                    None => {
                        ws.cfg.zoom = 1.;
                        ws.cfg.pan = View::default().pan;
                    }
                }
                cx.notify();
            }))
    };
    let toolbar = div()
        .absolute()
        .top_2()
        .right_2()
        .flex()
        .items_center()
        .gap_1()
        .px_1()
        .py(px(2.))
        .rounded_md()
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_xs()
        .text_color(muted)
        .child(format!("after {pass_name}"))
        .child(zoom_button("zoom-out", "−", Some(1. / 1.25)))
        .child(
            div()
                .w(px(36.))
                .flex()
                .justify_center()
                .child(format!("{:.0}%", zoom * 100.)),
        )
        .child(zoom_button("zoom-in", "+", Some(1.25)))
        .child(zoom_button("zoom-reset", "100%", None))
        .child(fit);

    div()
        .id("cfg")
        .relative()
        .size_full()
        .overflow_hidden()
        .font(mono(cx))
        .cursor(if ws.cfg.drag.is_some() {
            CursorStyle::ClosedHand
        } else {
            CursorStyle::OpenHand
        })
        .on_scroll(cx.listener(|ws, e: &ScrollEvent, _, cx| {
            let delta = e.delta.pixel_delta(px(16.));
            if e.modifiers.platform || e.modifiers.control {
                let factor = (1. + f32::from(delta.y) / 300.).clamp(0.5, 2.);
                ws.cfg.zoom = (ws.cfg.zoom * factor).clamp(0.2, 4.);
            } else {
                ws.cfg.pan += delta;
            }
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|ws, e: &MouseDownEvent, _, cx| {
                ws.cfg.drag = Some((e.position, ws.cfg.pan));
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(|ws, e: &MouseMoveEvent, _, cx| {
            if let Some((start, pan)) = ws.cfg.drag {
                if e.pressed_button != Some(MouseButton::Left) {
                    ws.cfg.drag = None;
                } else {
                    ws.cfg.pan = pan + (e.position - start);
                }
                cx.notify();
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|ws, _, _, cx| {
                ws.cfg.drag = None;
                cx.notify();
            }),
        )
        .child(graph)
        .children(titles)
        .children(nodes)
        .child(toolbar)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use purple_garden_inspect::Ir;
    use purple_garden_shared::config::Config;

    use super::{Layout, Node, layout, program};

    fn overlap(a: &Node, b: &Node) -> bool {
        a.origin.0 < b.origin.0 + b.size.0
            && b.origin.0 < a.origin.0 + a.size.0
            && a.origin.1 < b.origin.1 + b.size.1
            && b.origin.1 < a.origin.1 + a.size.1
    }

    #[test]
    fn every_block_gets_a_node_and_every_edge_a_route() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../examples");
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "garden") {
                continue;
            }
            let i =
                purple_garden_inspect::inspect(&std::fs::read(&path).unwrap(), &Config::default());
            for f in &i.functions {
                for pass in 0..f.snapshots.len() {
                    let ir = f.ir_at(pass);
                    let l = layout(ir, 7.);
                    assert_eq!(
                        l.nodes.len(),
                        ir.blocks.len(),
                        "{} {}",
                        path.display(),
                        f.name
                    );
                    let succs: usize = ir.blocks.iter().map(|b| b.succs.len()).sum();
                    assert_eq!(l.edges.len(), succs, "{} {}", path.display(), f.name);
                    for e in &l.edges {
                        assert_eq!(e.points.len() % 3, 1, "a bezier chain");
                        assert!(e.points.iter().all(|p| p.0.is_finite() && p.1.is_finite()));
                    }
                    for (a, na) in l.nodes.iter().enumerate() {
                        for nb in &l.nodes[a + 1..] {
                            assert!(
                                !overlap(na, nb),
                                "b{} overlaps b{} in {}",
                                na.block,
                                nb.block,
                                f.name
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn loops_get_back_edges() {
        use purple_garden_inspect::{Block, IrRow};
        // b0 -> b1 -> b2 -> b1, b2 -> b3
        let row = |text: &str, block| IrRow {
            pos: Some(0),
            indent: 1,
            text: text.to_string(),
            block: Some(block),
            span: None,
        };
        let ir = Ir {
            rows: vec![
                row("b0():", 0),
                row("b1():", 1),
                row("b2():", 2),
                row("b3():", 3),
            ],
            blocks: vec![
                Block {
                    id: 0,
                    succs: vec![1],
                    calls: vec![],
                    rows: (0, 0),
                },
                Block {
                    id: 1,
                    succs: vec![2],
                    calls: vec![],
                    rows: (1, 1),
                },
                Block {
                    id: 2,
                    succs: vec![1, 3],
                    calls: vec![],
                    rows: (2, 2),
                },
                Block {
                    id: 3,
                    succs: vec![],
                    calls: vec![],
                    rows: (3, 3),
                },
            ],
        };
        let l = layout(&ir, 7.);
        assert_eq!(l.edges.len(), 4);
        assert_eq!(
            l.edges.iter().filter(|e| e.back).count(),
            1,
            "{:#?}",
            l.edges
        );
    }

    #[test]
    fn self_tail_calls_have_no_edges() {
        let i = purple_garden_inspect::inspect(
            b"fn count(n:Int acc:Int) Int { match { n == 0 { acc } { count(n - 1 acc + 1) } } }\ncount(3 0)",
            &Config::default(),
        );
        let f = i.functions.iter().find(|f| f.name == "count").unwrap();
        let l = layout(f.final_ir(), 7.);
        assert!(
            l.edges.iter().all(|e| !e.back),
            "the tail call is a terminator, not an edge"
        );
    }

    #[test]
    fn programs_place_functions_side_by_side_with_call_edges() {
        let i = purple_garden_inspect::inspect(
            include_bytes!("../../../examples/fib.garden"),
            &Config::default(),
        );
        let shown: Vec<_> = i
            .functions
            .iter()
            .map(|f| (f.id, f.name.as_str(), f.final_ir()))
            .collect();
        let l = program(&shown, 7.);
        assert_eq!(l.titles.len(), shown.len());
        let blocks: usize = shown.iter().map(|(_, _, ir)| ir.blocks.len()).sum();
        assert_eq!(l.nodes.len(), blocks);
        // clusters don't overlap: every function's nodes stay right of the previous title
        for pair in l.titles.windows(2) {
            assert!(pair[1].origin.0 > pair[0].origin.0);
            let (prev, next) = (pair[0].func, pair[1].func);
            let prev_right = l
                .nodes
                .iter()
                .filter(|n| n.func == prev)
                .map(|n| n.origin.0 + n.size.0)
                .fold(0f32, f32::max);
            assert!(
                l.nodes
                    .iter()
                    .filter(|n| n.func == next)
                    .all(|n| n.origin.0 > prev_right)
            );
        }
        let calls: usize = shown
            .iter()
            .flat_map(|(_, _, ir)| &ir.blocks)
            .map(|b| b.calls.len())
            .sum();
        assert!(calls > 0);
        assert_eq!(l.edges.iter().filter(|e| e.call).count(), calls);
        for (a, na) in l.nodes.iter().enumerate() {
            for nb in &l.nodes[a + 1..] {
                assert!(!overlap(na, nb), "{na:?} overlaps {nb:?}");
            }
        }
        assert!(l.nodes.iter().all(|n| n.origin.1 >= super::TITLE));
        assert_eq!(program(&[], 7.), Layout::default());
    }

    #[test]
    fn empty_functions_lay_out_to_nothing() {
        let l = layout(
            &Ir {
                rows: vec![],
                blocks: vec![],
            },
            7.,
        );
        assert_eq!(l, Layout::default());
    }
}
