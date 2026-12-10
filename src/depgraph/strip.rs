//! Takes the comments (and the text of Python's triple-quoted strings) out of source text before its imports are read: every comment byte
//! becomes a space and every line break stays, so lines keep their places and a word inside a comment is never taken for an import.
//! Ordinary strings are kept as they are (an import names its file in one).

/// How a language writes its comments and strings.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// `//` and `/* */`; `single`: `'` opens a string (not in Rust, where it also marks a lifetime); `backtick`: a back-quoted string runs over lines.
    C { single: bool, backtick: bool },
    /// `#`, and `"""` / `'''` blocks.
    Python,
}

pub fn strip(text: &str, style: Style) -> String {
    let b = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        match style {
            Style::C { single, backtick } => {
                if c == b'/' && b.get(i + 1) == Some(&b'/') {
                    i = blank_line(b, i, &mut out);
                } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
                    out.extend_from_slice(b"  ");
                    i += 2;
                    while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) {
                        out.push(if b[i] == b'\n' { b'\n' } else { b' ' });
                        i += 1;
                    }
                    if i < b.len() {
                        out.extend_from_slice(b"  ");
                        i += 2;
                    }
                } else if c == b'"' || (c == b'\'' && single) || (c == b'`' && backtick) {
                    i = copy_string(b, i, &mut out, c == b'`');
                } else if c == b'\'' && is_char_literal(b, i) {
                    // A character literal in a language where `'` is not a string quote (`'"'` must not open a string).
                    let end = if b[i + 1] == b'\\' { i + 4 } else { i + 3 };
                    out.extend_from_slice(&b[i..end.min(b.len())]);
                    i = end.min(b.len());
                } else {
                    out.push(c);
                    i += 1;
                }
            }
            Style::Python => {
                if c == b'#' {
                    i = blank_line(b, i, &mut out);
                } else if (c == b'"' || c == b'\'') && b.get(i + 1) == Some(&c) && b.get(i + 2) == Some(&c) {
                    out.extend_from_slice(b"   ");
                    i += 3;
                    while i < b.len() && !(b[i] == c && b.get(i + 1) == Some(&c) && b.get(i + 2) == Some(&c)) {
                        if b[i] == b'\\' && i + 1 < b.len() {
                            out.push(b' ');
                            i += 1;
                        }
                        out.push(if b[i] == b'\n' { b'\n' } else { b' ' });
                        i += 1;
                    }
                    if i < b.len() {
                        out.extend_from_slice(b"   ");
                        i += 3;
                    }
                } else if c == b'"' || c == b'\'' {
                    i = copy_string(b, i, &mut out, false);
                } else {
                    out.push(c);
                    i += 1;
                }
            }
        }
    }
    // Only ASCII bytes were replaced, by ASCII bytes: what is left is the text with its multi-byte characters whole.
    String::from_utf8_lossy(&out).into_owned()
}

/// Blanks to the end of the line (the line break stays); returns the index of the line break.
fn blank_line(b: &[u8], mut i: usize, out: &mut Vec<u8>) -> usize {
    while i < b.len() && b[i] != b'\n' {
        out.push(b' ');
        i += 1;
    }
    i
}

/// Copies a string that opens at `i` (up to its closing quote; an ordinary one also ends at a line break); returns the index after it.
fn copy_string(b: &[u8], mut i: usize, out: &mut Vec<u8>, multiline: bool) -> usize {
    let quote = b[i];
    out.push(quote);
    i += 1;
    while i < b.len() {
        let c = b[i];
        if c == b'\\' && !multiline && i + 1 < b.len() && b[i + 1] != b'\n' {
            out.extend_from_slice(&b[i..i + 2]);
            i += 2;
            continue;
        }
        if c == b'\n' && !multiline {
            return i;
        }
        out.push(c);
        i += 1;
        if c == quote {
            break;
        }
    }
    i
}

fn is_char_literal(b: &[u8], i: usize) -> bool {
    (b.get(i + 2) == Some(&b'\'') && b.get(i + 1).is_some_and(|c| *c != b'\\' && *c != b'\n')) || (b.get(i + 1) == Some(&b'\\') && b.get(i + 3) == Some(&b'\''))
}

#[cfg(test)]
mod tests {
    use super::*;

    const JS: Style = Style::C { single: true, backtick: true };

    #[test]
    fn comments_become_blanks_and_lines_stay() {
        let text = "a // import x from 'no'\nb /* import y\nfrom 'no' */ c\n";
        let out = strip(text, JS);
        assert_eq!(out.lines().count(), text.lines().count());
        assert!(!out.contains("import"));
        assert!(out.starts_with("a "));
        assert!(out.contains("b "));
    }

    #[test]
    fn strings_keep_their_slashes() {
        let out = strip("import a from \"http://x//y\" // gone\n", JS);
        assert!(out.contains("\"http://x//y\""));
        assert!(!out.contains("gone"));
    }

    #[test]
    fn a_rust_lifetime_and_a_quote_character_do_not_open_strings() {
        let rust = Style::C { single: false, backtick: false };
        let out = strip("fn f<'a>(x: &'a str) { let q = '\"'; } // c\nmod real;\n", rust);
        assert!(out.contains("mod real;"));
        assert!(!out.contains("// c"));
    }

    #[test]
    fn python_docstrings_and_hashes_are_blanked() {
        let out = strip("\"\"\"\nimport nope\n\"\"\"\nimport yes  # import no\nx = '#kept'\n", Style::Python);
        assert!(!out.contains("nope") && !out.contains("# import"));
        assert!(out.contains("import yes"));
        assert!(out.contains("'#kept'"));
        assert_eq!(out.lines().count(), 5);
    }

    #[test]
    fn multibyte_text_survives() {
        let out = strip("한글 // 주석\nimport 'a'\n", JS);
        assert!(out.contains("한글"));
        assert!(out.contains("import 'a'"));
    }
}
