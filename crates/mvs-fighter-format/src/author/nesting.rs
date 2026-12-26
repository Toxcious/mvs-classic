//! The depth of a TOML text, measured before it is parsed. The parser limits brackets and dotted keys each on its own,
//! so a small file can multiply them into a tree deep enough to overflow the stack, which no caller can catch.

const MOST: usize = 64;

/// Where the text first nests deeper than any fighter needs. Every bracket counts, and every dot of a key.
/// Only strings and comments need care: a text wrong in any other way is left for the parser to refuse.
pub(super) fn too_deep(text: &str) -> Option<usize> {
    let b = text.as_bytes();
    let mut open: Vec<usize> = Vec::new();
    let (mut depth, mut dots, mut i) = (0, 0, 0);
    while i < b.len() {
        match b[i] {
            b'#' => {
                i += b[i..].iter().position(|&c| c == b'\n').unwrap_or(b.len() - i);
                continue;
            }
            b'"' | b'\'' => {
                i = string_end(b, i);
                continue;
            }
            b'[' | b'{' => {
                open.push(dots + 1);
                depth += dots + 1;
                dots = 0;
            }
            b']' | b'}' => {
                depth -= open.pop().unwrap_or(0);
                dots = 0;
            }
            b',' | b'\n' => dots = 0,
            b'.' => dots += 1,
            _ => {}
        }
        if depth + dots > MOST {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The place after the string that starts at `i`.
fn string_end(b: &[u8], i: usize) -> usize {
    let quote = b[i];
    let long = b[i..].starts_with(&[quote; 3]);
    let mut j = i + if long { 3 } else { 1 };
    while j < b.len() {
        match b[j] {
            b'\\' if quote == b'"' => j += 1,
            // (an unclosed string: the parser stops here too)
            b'\n' if !long => return j,
            c if c == quote && !long => return j + 1,
            c if c == quote && b[j..].starts_with(&[quote; 3]) => {
                // Up to two quotes may stand before the closing three.
                let run = b[j..].iter().take(5).take_while(|&&c| c == quote).count();
                return j + run;
            }
            _ => {}
        }
        j += 1;
    }
    b.len()
}

#[cfg(test)]
mod tests {
    use super::too_deep;

    #[test]
    fn brackets_and_dotted_keys_count_together() {
        let key = vec!["a"; 78].join(".");
        let short = vec!["a"; 20].join(".");
        assert!(too_deep(&format!("x={}1{}", format!("{{{key}=").repeat(75), "}".repeat(75))).is_some());
        assert!(too_deep(&format!("x={}1{}", format!("{{{short}=").repeat(4), "}".repeat(4))).is_some());
        assert!(too_deep(&format!("x={}{}", "[".repeat(65), "]".repeat(65))).is_some());
        assert!(
            super::super::header_text(&format!("x={}", format!("{{{key}=").repeat(75)))
                .is_err_and(|e| e.contains("deep"))
        );
    }

    #[test]
    fn numbers_strings_and_comments_do_not_nest() {
        let dots = ".[{".repeat(100);
        for ok in [
            format!("a=[{}]", "1.5, ".repeat(500)),
            format!("a=[{}]", "[1.5, {b=2.5}],\n".repeat(500)),
            "[a.b.c]\nd.e=1.5\n".repeat(200),
            format!("# {dots}\na='{dots}'\nb=\"\\\"{dots}\"\n"),
            format!("a=\"\"\"\n\"{dots}\n\"\"\"\"\"\nb='''{dots}\n'''\nc=\"\""),
        ] {
            assert_eq!(too_deep(&ok), None, "{ok}");
        }
        // Text after a string is still read.
        let deep = "[".repeat(70);
        for bad in [format!("a=\"\"\nb={deep}"), format!("a=\"\"\"x\"\"\"\"\"\nb={deep}"), format!("a='\\'\nb={deep}")]
        {
            assert!(too_deep(&bad).is_some(), "{bad}");
        }
    }
}
