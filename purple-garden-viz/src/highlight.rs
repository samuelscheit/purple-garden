//! Syntax highlighting: the editor highlights with the compiler's own lexer, the listings with the
//! [`Class`]es the terminal dumps paint, both resolved through the theme's syntax colors.

use std::ops::Range;

use gpui_kit::{
    component::{
        ActiveTheme as _,
        input::{EditorState, FoldRange, InputEdit, InputHighlighter, Rope},
    },
    *,
};
use purple_garden_frontend::lex::{self, Lexer, Type};
use purple_garden_shared::ansi::Class;

/// The editor's language name for purple garden.
pub const LANGUAGE: &str = "garden";

/// The theme's syntax highlight name for a token.
fn token_name(t: &Type<'_>, next: Option<&Type<'_>>) -> Option<&'static str> {
    Some(match t {
        Type::S(_) => "string",
        Type::I(_) | Type::D(_) => "number",
        Type::Doc(_) => "comment.doc",
        Type::Ident(_) if next == Some(&Type::BraceLeft) => "function",
        Type::Ident(_) => "variable",
        Type::BraceLeft
        | Type::BraceRight
        | Type::BraketLeft
        | Type::BraketRight
        | Type::CurlyLeft
        | Type::CurlyRight => "punctuation.bracket",
        Type::Dot | Type::Colon => "punctuation.delimiter",
        Type::Plus
        | Type::Minus
        | Type::Asteriks
        | Type::Slash
        | Type::Percent
        | Type::Equal
        | Type::DoubleEqual
        | Type::LessThan
        | Type::GreaterThan
        | Type::Exclaim
        | Type::NotEqual
        | Type::Question => "operator",
        Type::Eof => return None,
        other => {
            let word = other.as_str();
            if lex::type_doc(word).is_some() {
                "type"
            } else if matches!(word, "true" | "false") {
                "boolean"
            } else {
                "keyword"
            }
        }
    })
}

/// Byte ranges of `source` and their highlight names, ascending and non-overlapping. Comments are
/// whatever the lexer skips starting with `#`.
#[must_use]
pub fn garden_tokens(source: &str) -> Vec<(Range<usize>, &'static str)> {
    let bytes = source.as_bytes();
    let mut lexer = Lexer::new(bytes);
    let mut tokens = Vec::new();
    loop {
        let token = lexer.one();
        if token.t == Type::Eof {
            break;
        }
        tokens.push(token);
    }

    let line_end = |from: usize| {
        bytes[from..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(bytes.len(), |i| from + i)
    };
    let mut out = Vec::with_capacity(tokens.len());
    let mut at = 0;
    let comments = |out: &mut Vec<(Range<usize>, &'static str)>, gap: Range<usize>| {
        let mut i = gap.start;
        while i < gap.end {
            if bytes[i] == b'#' {
                let end = line_end(i).min(gap.end);
                out.push((i..end, "comment"));
                i = end;
            } else {
                i += 1;
            }
        }
    };
    for (i, token) in tokens.iter().enumerate() {
        let start = token.start.min(bytes.len());
        let len = match token.t {
            // quotes included
            Type::S(s) => s.len() + 2,
            Type::Doc(_) => line_end(start) - start,
            t => t.as_str().len(),
        };
        let end = (start + len).min(bytes.len());
        if start < at {
            continue;
        }
        comments(&mut out, at..start);
        if let Some(name) = token_name(&token.t, tokens.get(i + 1).map(|t| &t.t)) {
            out.push((start..end, name));
        }
        at = end;
    }
    comments(&mut out, at..bytes.len());
    out
}

/// [`InputHighlighter`] lexing the whole document on every change: the lexer runs at hundreds of
/// MB/s, far below a frame for any source the editor holds.
#[derive(Default)]
pub struct GardenHighlighter {
    tokens: Vec<(Range<usize>, &'static str)>,
}

impl InputHighlighter for GardenHighlighter {
    fn language(&self) -> SharedString {
        LANGUAGE.into()
    }

    fn update(
        &mut self,
        _: Option<InputEdit>,
        text: &Rope,
        _: bool,
        _: &mut Window,
        _: &mut Context<EditorState>,
    ) {
        self.tokens = garden_tokens(&text.to_string());
    }

    fn styles(
        &self,
        range: &Range<usize>,
        resolver: &dyn gpui_kit::component::input::HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut out = Vec::new();
        let mut at = range.start;
        let first = self.tokens.partition_point(|(r, _)| r.end <= range.start);
        for (r, name) in &self.tokens[first..] {
            if r.start >= range.end {
                break;
            }
            let start = r.start.max(range.start);
            let end = r.end.min(range.end);
            if at < start {
                out.push((at..start, HighlightStyle::default()));
            }
            out.push((start..end, resolver.style(name).unwrap_or_default()));
            at = end;
        }
        if at < range.end {
            out.push((at..range.end, HighlightStyle::default()));
        }
        out
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

/// The theme's syntax style a listing [`Class`] is painted in.
#[must_use]
pub fn class_style(class: Class, cx: &App) -> HighlightStyle {
    let name = match class {
        Class::Addr | Class::Comment => "comment",
        Class::Mnem => "keyword",
        Class::Flow => "keyword",
        Class::Reg => "variable",
        Class::Imm => "number",
        Class::Label => "label",
        Class::Func => "function",
        Class::Block => "title",
        Class::Section => "title",
        Class::Type => "type",
        Class::Dead => "hint",
    };
    let mut style = cx.theme().highlight_theme.style(name).unwrap_or_default();
    if matches!(class, Class::Flow | Class::Block | Class::Func) {
        style.font_weight = Some(FontWeight::SEMIBOLD);
    }
    style
}

/// `highlights` with their classes resolved to styles.
#[must_use]
pub fn styled(
    highlights: &[(Range<usize>, Class)],
    cx: &App,
) -> Vec<(Range<usize>, HighlightStyle)> {
    highlights
        .iter()
        .map(|(range, class)| (range.clone(), class_style(*class, cx)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::garden_tokens;

    fn names(src: &str) -> Vec<(&str, &'static str)> {
        garden_tokens(src)
            .into_iter()
            .map(|(r, n)| (&src[r], n))
            .collect()
    }

    #[test]
    fn tokens_cover_keywords_strings_numbers_and_comments() {
        let src = "import \"io\" # comment\nfn f(a:Int) Int { io.println(a + 1.5) }";
        let got = names(src);
        assert!(got.contains(&("import", "keyword")), "{got:?}");
        assert!(got.contains(&("\"io\"", "string")), "{got:?}");
        assert!(got.contains(&("# comment", "comment")), "{got:?}");
        assert!(got.contains(&("fn", "keyword")), "{got:?}");
        assert!(got.contains(&("f", "function")), "{got:?}");
        assert!(got.contains(&("Int", "type")), "{got:?}");
        assert!(got.contains(&("println", "function")), "{got:?}");
        assert!(got.contains(&("1.5", "number")), "{got:?}");
        assert!(got.contains(&("+", "operator")), "{got:?}");
    }

    #[test]
    fn tokens_ascend_without_overlap_and_stay_in_bounds() {
        for src in [
            "",
            "#",
            "# only a comment",
            "\"unterminated",
            "#! doc\nfn a() {}",
            "let x = 1 # trailing\n# next\nx",
            "ü = \"ä\" # ö",
        ] {
            let tokens = garden_tokens(src);
            let mut at = 0;
            for (r, _) in &tokens {
                assert!(
                    r.start >= at && r.start <= r.end && r.end <= src.len(),
                    "{src:?}: {tokens:?}"
                );
                assert!(
                    src.is_char_boundary(r.start) && src.is_char_boundary(r.end),
                    "{src:?}"
                );
                at = r.end;
            }
        }
    }

    #[test]
    fn doc_comments_run_to_the_end_of_their_line() {
        let got = names("#! adds one\nfn f() {}");
        assert_eq!(got[0], ("#! adds one", "comment.doc"));
    }
}
