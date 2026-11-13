//! Bytecode, x86-64 and the plain text dumps.

use std::rc::Rc;

use gpui_kit::{component::ActiveTheme as _, *};
use purple_garden_inspect::{BcLine, BcLineKind, Function, Inspection};
use purple_garden_shared::ansi::Class;

use super::{Line, Tone, listing, placeholder};
use crate::app::Workspace;

/// The bytecode of `functions`, labels included, `None` for all of it.
#[must_use]
pub fn bytecode_lines(inspection: &Inspection, functions: Option<&[&Function]>) -> Vec<Line> {
    inspection
        .bytecode
        .iter()
        .filter(|l| functions.is_none_or(|fs| fs.iter().any(|f| l.func == Some(f.id))))
        .map(bytecode_line)
        .collect()
}

fn bytecode_line(l: &BcLine) -> Line {
    match l.kind {
        BcLineKind::Func => Line {
            gutter: format!("{:04x}", l.pc).into(),
            text: format!("<{}>:", l.text).into(),
            highlights: vec![(0..l.text.len() + 3, Class::Func)],
            tone: Tone::Label,
            ..Line::default()
        },
        BcLineKind::Block => Line {
            gutter: format!("{:04x}", l.pc).into(),
            text: format!("<{}>:", l.text).into(),
            highlights: vec![(0..l.text.len() + 3, Class::Block)],
            tone: Tone::Label,
            ..Line::default()
        },
        BcLineKind::Op => Line {
            gutter: format!("{:04x}", l.pc).into(),
            highlights: purple_garden_bc::dis::highlight_instr(&l.text)
                .into_iter()
                .map(|(r, c)| (r.start + 2..r.end + 2, c))
                .collect(),
            text: format!("  {}", l.text).into(),
            row: l.func.zip(l.row),
            tone: Tone::Normal,
        },
    }
}

/// The x86-64 code of `functions`, a function without names why there is none.
#[must_use]
pub fn x86_lines(functions: &[&Function]) -> Vec<Line> {
    let mut out = Vec::new();
    for f in functions {
        if !out.is_empty() {
            out.push(Line::default());
        }
        match function_x86_lines(f) {
            Ok(lines) => out.extend(lines),
            Err(reason) => {
                let label = format!("f{} <{}>", f.id, f.name);
                out.push(Line {
                    text: format!("{label}:").into(),
                    highlights: vec![(0..label.len() + 1, Class::Func)],
                    tone: Tone::Label,
                    ..Line::default()
                });
                let text = format!("  ; stays bytecode: {reason}");
                out.push(Line {
                    highlights: vec![(0..text.len(), Class::Comment)],
                    text: text.into(),
                    tone: Tone::Muted,
                    ..Line::default()
                });
            }
        }
    }
    out
}

/// The x86-64 code of `f`, or why there is none.
fn function_x86_lines(f: &Function) -> Result<Vec<Line>, String> {
    let native = f.x86.as_ref().map_err(Clone::clone)?;
    let mut out = Vec::with_capacity(native.lines.len() * 5 / 4);
    for l in &native.lines {
        if let Some(label) = &l.label {
            out.push(Line {
                gutter: format!("{:04x}", l.offset).into(),
                text: format!("{label}:").into(),
                highlights: vec![(
                    0..label.len() + 1,
                    if label.starts_with('b') {
                        Class::Block
                    } else {
                        Class::Func
                    },
                )],
                tone: Tone::Label,
                ..Line::default()
            });
        }
        let text = format!("  {:<30} {}", l.bytes, l.text);
        let at = 2 + 30.max(l.bytes.len()) + 1;
        let mut highlights = vec![(2..2 + l.bytes.len(), Class::Addr)];
        if !l.data {
            highlights.extend(
                x86_highlights(&l.text)
                    .into_iter()
                    .map(|(r, c)| (r.start + at..r.end + at, c)),
            );
        }
        out.push(Line {
            gutter: format!("{:04x}", l.offset).into(),
            text: text.into(),
            highlights,
            row: l.row.map(|row| (f.id, row)),
            tone: if l.data || l.row.is_none() {
                Tone::Muted
            } else {
                Tone::Normal
            },
        });
    }
    Ok(out)
}

/// Highlights of an intel syntax instruction: mnemonic, registers, immediates and labels.
#[must_use]
pub fn x86_highlights(text: &str) -> Vec<(std::ops::Range<usize>, Class)> {
    let mnem_end = text.find(' ').unwrap_or(text.len());
    let mnem = &text[..mnem_end];
    let flow = matches!(mnem, "jmp" | "call" | "ret" | "int3") || mnem.starts_with('j');
    let mut out = vec![(0..mnem_end, if flow { Class::Flow } else { Class::Mnem })];
    let operands = text[mnem_end..].trim_start();
    let at = text.len() - operands.len();
    // a branch target the symbol resolver named: `b3`, `fib+0x88`, `f1 <fib>`
    if flow && !operands.is_empty() && !operands.contains('[') && !operands.starts_with("0x") {
        let register = operands.starts_with('r') || operands.starts_with('e');
        if !register || operands.contains('+') || operands.contains('<') {
            out.push((at..text.len(), Class::Label));
            return out;
        }
    }
    let bytes = text.as_bytes();
    let mut i = at;
    while i < bytes.len() {
        if !(bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        let word = &text[start..i];
        let class = if word.starts_with(|c: char| c.is_ascii_digit()) {
            Class::Imm
        } else if matches!(word, "qword" | "dword" | "word" | "byte" | "ptr") {
            Class::Comment
        } else {
            Class::Reg
        };
        out.push((start..i, class));
    }
    out
}

/// A plain text dump, one line per line.
#[must_use]
pub fn text_lines(text: &str) -> Vec<Line> {
    text.lines()
        .enumerate()
        .map(|(i, l)| Line {
            gutter: (i + 1).to_string().into(),
            text: l.to_string().into(),
            ..Line::default()
        })
        .collect()
}

pub fn render_bytecode(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let functions = ws.shown();
    let lines = bytecode_lines(&ws.inspection, (!ws.all).then_some(&functions[..]));
    if lines.is_empty() {
        let why = match functions.first() {
            Some(f) if f.unused => "Unused, so never lowered to bytecode",
            Some(_) => "No bytecode",
            None => "No function to show",
        };
        return placeholder(why, cx).into_any_element();
    }
    listing(
        "bytecode",
        Rc::new(lines),
        ws.links(),
        &ws.scroll.bytecode,
        cx,
    )
    .into_any_element()
}

pub fn render_x86(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let functions = ws.shown();
    if functions.is_empty() {
        return placeholder("No function to show", cx).into_any_element();
    }
    let natives: Vec<_> = functions
        .iter()
        .filter_map(|f| f.x86.as_ref().ok())
        .collect();
    let size: usize = natives.iter().map(|n| n.size).sum();
    let note = format!(
        "{} of {} functions, {size} bytes, compiled by the x86-64 backend{}",
        natives.len(),
        functions.len(),
        if cfg!(target_arch = "x86_64") {
            ""
        } else {
            " · shown only, this host can't run it"
        }
    );
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px_3()
                .py_1()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .border_b_1()
                .border_color(cx.theme().border)
                .child(note),
        )
        .child(div().flex_1().child(listing(
            "x86",
            Rc::new(x86_lines(&functions)),
            ws.links(),
            &ws.scroll.x86,
            cx,
        )))
        .into_any_element()
}

pub fn render_text(
    id: &'static str,
    text: &str,
    empty: &str,
    cx: &mut Context<Workspace>,
    scroll: &UniformListScrollHandle,
) -> AnyElement {
    if text.trim().is_empty() {
        return placeholder(empty.to_string(), cx).into_any_element();
    }
    listing(
        id,
        Rc::new(text_lines(text)),
        super::Links::default(),
        scroll,
        cx,
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use purple_garden_shared::ansi::Class;

    use super::x86_highlights;

    #[test]
    fn x86_highlights_tell_registers_from_immediates_and_labels() {
        let text = "call    f1 <fib>";
        let h = x86_highlights(text);
        let words: Vec<_> = h.iter().map(|(r, c)| (&text[r.clone()], *c)).collect();
        assert_eq!(words, [("call", Class::Flow), ("f1 <fib>", Class::Label)]);

        let text = "mov     rax, qword ptr [rbx+0x1e8]";
        let words: Vec<_> = x86_highlights(text)
            .into_iter()
            .map(|(r, c)| (&text[r], c))
            .collect();
        assert_eq!(words[0], ("mov", Class::Mnem));
        assert!(words.contains(&("rax", Class::Reg)));
        assert!(words.contains(&("qword", Class::Comment)));
        assert!(words.contains(&("rbx", Class::Reg)));
        assert!(words.contains(&("0x1e8", Class::Imm)));

        let text = "call    rax";
        let words: Vec<_> = x86_highlights(text)
            .into_iter()
            .map(|(r, c)| (&text[r], c))
            .collect();
        assert_eq!(words, [("call", Class::Flow), ("rax", Class::Reg)]);

        let text = "jmp     fib+0x88";
        let words: Vec<_> = x86_highlights(text)
            .into_iter()
            .map(|(r, c)| (&text[r], c))
            .collect();
        assert_eq!(words, [("jmp", Class::Flow), ("fib+0x88", Class::Label)]);

        let text = "jne     b2";
        let words: Vec<_> = x86_highlights(text)
            .into_iter()
            .map(|(r, c)| (&text[r], c))
            .collect();
        assert_eq!(words, [("jne", Class::Flow), ("b2", Class::Label)]);
        for text in ["", "ret", "jmp     fib+0x88"] {
            for (r, _) in x86_highlights(text) {
                assert!(r.end <= text.len());
            }
        }
    }
}
