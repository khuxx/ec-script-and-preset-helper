//! AE-mode copies of After Effects scripts: a header that sets the host name and defines array
//! maths, then the script with `+ - * /` and unary minus turned into calls to it by EffectCraft's
//! own expression rewriter (`effectcraft_expr::rewrite`).
//!
//! That rewriter takes at most 4 MiB, and big panels are larger, so the script is cut into pieces at
//! line ends of one bracket depth (inside the usual `(function () { … })()` wrapper) and each
//! balanced piece is rewritten on its own.

pub mod ffx_preset;
pub mod fx_names;
pub mod jsxbin;
pub mod search;

/// How a script's copy in another folder begins; Search knows its own copies by it.
pub const COPY_START: &str = "#includepath \"";

use effectcraft_expr::rewrite::{MAX_REWRITTEN_BYTES, rewrite};

const HEADER: &str = include_str!("header.js");
/// Source bytes per rewritten piece: the rewrite grows code, so well under the rewriter's limit.
const PIECE: usize = MAX_REWRITTEN_BYTES / 8;

/// What `ae_mode` did.
#[derive(Debug, Default, PartialEq)]
pub struct Stats {
    pub pieces: usize,
    /// Pieces left as they were (unbalanced at the cut depth, or the rewriter refused them).
    pub kept: usize,
    pub kept_bytes: usize,
    /// For each kept piece: its line number and why.
    pub kept_at: Vec<(usize, String)>,
}

/// The control sets After Effects has built in that `src` adds by name, as the header's `files`
/// (match name to preset file). The preset goes to the temp folder, where decoded scripts go too.
fn built_in_controls(src: &str) -> String {
    const NAME: &str = "Pseudo/ADBE Trace Path";
    let file = std::env::temp_dir().join("ec-script-helper").join("trace_path.ecpreset");
    let written = src.contains(NAME)
        && file.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok())
        && std::fs::write(&file, include_str!("trace_path.ecpreset")).is_ok();
    if written { serde_json::json!({ NAME: file.to_string_lossy().replace('\\', "/") }).to_string() } else { "{}".into() }
}

/// The AE-mode copy of `src`, answering `host` as the application name.
pub fn ae_mode(src: &str, host: &str) -> (String, Stats) {
    // ExtendScript has no strict mode: a "use strict" line would make undeclared assignments throw.
    let sloppy: String = src
        .split_inclusive('\n')
        .map(|l| if matches!(l.trim(), "\"use strict\";" | "'use strict';" | "\"use strict\"" | "'use strict'") { "\n" } else { l })
        .collect();
    let sloppy = optional_groups(&sloppy);
    let src = sloppy.as_str();
    let host_js = format!("\"{}\"", host.replace('\\', "\\\\").replace('"', "\\\""));
    let mut out = HEADER.replace("__HOST__", &host_js).replace("__FILES__", &built_in_controls(src));
    // Try the usual cut depth and the 3 that leave the fewest bytes unbalanced; keep the copy that
    // rewrote the most (decoded JSXBIN and hand-written panels nest differently).
    let ends = line_ends(src);
    let unbalanced = |d: i64| pieces_at(src, &ends, d).iter().filter(|p| !p.1).map(|p| p.0.len()).sum::<usize>();
    let mut depths: Vec<i64> = (0..16).collect();
    depths.sort_by_key(|d| (unbalanced(*d), *d));
    depths.truncate(3);
    let usual = usual_depth(&ends);
    if !depths.contains(&usual) {
        depths.insert(0, usual);
    }
    let mut best: Option<(String, Stats)> = None;
    for d in depths {
        let (mut body, mut stats) = (String::new(), Stats::default());
        add(&mut body, &mut stats, src, Some(d), 1, 8);
        if best.as_ref().is_none_or(|b| (stats.kept_bytes, stats.kept) < (b.1.kept_bytes, b.1.kept)) {
            best = Some((body, stats));
        }
    }
    let (body, stats) = best.unwrap_or_default();
    out.push_str(&body);
    (out, stats)
}

/// Rewrites `src` (starting at line `line`) into `out`, piece by piece. A piece the rewriter
/// refuses is cut again one bracket level deeper, up to 8 levels.
fn add(out: &mut String, stats: &mut Stats, src: &str, depth: Option<i64>, mut line: usize, left: u8) {
    for (piece, balanced) in pieces(src, depth) {
        let done = if balanced { rewrite(piece) } else { "throw new RangeError(\"unbalanced at the cut depth\")".into() };
        match done.strip_prefix("throw new RangeError(") {
            None => {
                stats.pieces += 1;
                out.push_str(&keyword_space(&done));
            }
            Some(_) if balanced && left > 0 && piece.len() < src.len() => add(out, stats, piece, Some(1), line, left - 1),
            // Goes above the cut depth (the code around a wrapped library): cut it where it leaves least.
            Some(_) if !balanced && left > 0 && best_cut(piece).is_some() => add(out, stats, piece, best_cut(piece), line, left - 1),
            Some(why) => {
                stats.pieces += 1;
                // The wrappers around a cut are expected; only report code the rewriter refused.
                if balanced {
                    stats.kept_at.push((line, why.chars().take(90).collect()));
                }
                stats.kept += 1;
                stats.kept_bytes += piece.len();
                out.push_str(piece);
            }
        }
        line += piece.matches('\n').count();
    }
}

/// The depth (counted from the piece's start) whose cut leaves the fewest bytes of `piece` unbalanced; `None` if no cut helps.
fn best_cut(piece: &str) -> Option<i64> {
    let ends = line_ends(piece);
    let depths: std::collections::BTreeSet<i64> = ends.iter().map(|e| e.1).collect();
    let left = |d: i64| pieces_at(piece, &ends, d).iter().filter(|p| !p.1).map(|p| p.0.len()).sum::<usize>();
    depths.into_iter().map(|d| (left(d), d)).min().filter(|b| b.0 < piece.len()).map(|b| b.1)
}

/// The rewriter turns `return(a+c)/b` into `return__div(…)`: put the space back after keywords.
/// shortcut: a fix here, not in EffectCraft's rewriter; drop it once the rewriter keeps the space.
fn keyword_space(code: &str) -> String {
    let mut out = code.to_string();
    for kw in ["return", "typeof", "case", "in", "else", "throw", "do", "void", "delete", "new", "instanceof"] {
        for f in ["__add(", "__sub(", "__mul(", "__div(", "__neg("] {
            let glued = format!("{kw}{f}");
            let mut from = 0;
            while let Some(k) = out.get(from..).and_then(|s| s.find(&glued)).map(|k| k + from) {
                let before = out.get(..k).and_then(|s| s.chars().next_back());
                from = k + glued.len();
                if !before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$') {
                    out.insert(k + kw.len(), ' ');
                    from += 1;
                }
            }
        }
    }
    out
}

/// ExtendScript tries an optional group `(a+)?` with all it can take, then without it, and only then with
/// less; JavaScript tries with less before without (measured in After Effects). `/^…/` becomes
/// `__opt(/^…/, /^…/)`: the second takes all or nothing, `(?=(a+))\1`, and is tried first (header.js).
/// shortcut: only patterns that start with `^`, without `g`, and capturing groups with nothing nested,
/// no `|`, that end in `+` or `*`; widen when a script needs it.
fn optional_groups(src: &str) -> String {
    let (mut out, mut from) = (String::with_capacity(src.len()), 0);
    for (a, b) in scan(src).1 {
        let re = src.get(a..b).unwrap_or("");
        let flags: String = src.get(b + 1..).unwrap_or("").chars().take_while(char::is_ascii_alphabetic).collect();
        let whole = whole_groups(re);
        if whole != re && re.starts_with('^') && !flags.contains('g') {
            out.push_str(src.get(from..a - 1).unwrap_or(""));
            out.push_str(&format!("__opt(/{re}/{flags}, /{whole}/{flags})"));
            from = b + 1 + flags.len();
        }
    }
    out.push_str(src.get(from..).unwrap_or(""));
    out
}

fn whole_groups(re: &str) -> String {
    let b = re.as_bytes();
    let (mut out, mut from, mut i, mut class, mut n) = (String::new(), 0, 0, false, 0);
    // The capturing group being read: its start and number, while nothing in it rules it out.
    let mut open: Option<(usize, i32)> = None;
    while let Some(&c) = b.get(i) {
        match c {
            b'\\' => i += 1,
            b'[' => class = true,
            b']' => class = false,
            _ if class => {}
            b'(' if b.get(i + 1) == Some(&b'?') => open = None,
            b'(' => {
                n += 1;
                open = Some((i, n));
            }
            b'|' => open = None,
            b')' => {
                if let Some((start, n)) = open.take()
                    && matches!(b.get(i - 1), Some(b'+' | b'*'))
                    && b.get(i + 1) == Some(&b'?')
                    && b.get(i + 2) != Some(&b'?')
                {
                    out.push_str(re.get(from..start).unwrap_or(""));
                    out.push_str(&format!("(?:(?={})\\{n})", re.get(start..=i).unwrap_or("")));
                    from = i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    out.push_str(re.get(from..).unwrap_or(""));
    out
}

/// Each line end: (byte offset after the `\n`, depth there, lowest depth on the line).
fn line_ends(src: &str) -> Vec<(usize, i64, i64)> {
    scan(src).0
}

/// The line ends of `src`, and where the text between the slashes of each regular expression is.
fn scan(src: &str) -> (Vec<(usize, i64, i64)>, Vec<(usize, usize)>) {
    let b = src.as_bytes();
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    let (mut i, mut depth, mut low) = (0usize, 0i64, 0i64);
    // Whether a `/` here starts a regular expression (after an operator or keyword) or divides.
    let mut regex_ok = true;
    let (mut ends, mut regexes) = (Vec::new(), Vec::new());
    while i < b.len() {
        let c = at(i);
        match c {
            b'\n' => {
                i += 1;
                ends.push((i, depth, low));
                low = depth;
                continue;
            }
            b' ' | b'\t' | b'\r' => {
                i += 1;
                continue;
            }
            b'/' if at(i + 1) == b'/' => {
                i = src.get(i..).and_then(|s| s.find('\n')).map_or(b.len(), |n| i + n);
                continue;
            }
            b'/' if at(i + 1) == b'*' => {
                // No cut inside a block comment.
                i = src.get(i + 2..).and_then(|s| s.find("*/")).map_or(b.len(), |n| i + 2 + n + 2);
                continue;
            }
            b'"' | b'\'' => {
                i += 1;
                while i < b.len() && at(i) != c && at(i) != b'\n' {
                    i += if at(i) == b'\\' { 2 } else { 1 };
                }
            }
            b'/' if regex_ok => {
                let mut class = false;
                i += 1;
                let start = i;
                while i < b.len() && at(i) != b'\n' && (class || at(i) != b'/') {
                    match at(i) {
                        b'\\' => i += 1,
                        b'[' => class = true,
                        b']' => class = false,
                        _ => {}
                    }
                    i += 1;
                }
                if at(i) == b'/' {
                    regexes.push((start, i));
                }
            }
            c if c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 0x80 => {
                let start = i;
                while i < b.len() && (at(i).is_ascii_alphanumeric() || matches!(at(i), b'_' | b'$') || at(i) >= 0x80) {
                    i += 1;
                }
                let word = src.get(start..i).unwrap_or("");
                regex_ok = matches!(word, "return" | "typeof" | "in" | "new" | "delete" | "void" | "throw" | "case" | "do" | "else" | "instanceof");
                continue;
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                low = low.min(depth);
            }
            _ => {}
        }
        regex_ok = !matches!(c, b')' | b']' | b'}' | b'"' | b'\'' | b'/');
        i += 1;
    }
    ends.push((b.len(), depth, low));
    (ends, regexes)
}

/// `src` in pieces of about `PIECE` bytes, cut at line ends of the shallowest depth most lines end
/// at; `true` marks a balanced piece (starts and ends at that depth and never goes above it).
fn pieces(src: &str, depth: Option<i64>) -> Vec<(&str, bool)> {
    let ends = line_ends(src);
    let depth = depth.unwrap_or_else(|| usual_depth(&ends));
    pieces_at(src, &ends, depth)
}

/// The shallowest depth with 1 in 100 line ends, or 0: the cut that suits hand-written panels.
fn usual_depth(ends: &[(usize, i64, i64)]) -> i64 {
    (0..16).find(|d| ends.iter().filter(|e| e.1 == *d).count() * 100 >= ends.len()).unwrap_or(0)
}

fn pieces_at<'a>(src: &'a str, ends: &[(usize, i64, i64)], depth: i64) -> Vec<(&'a str, bool)> {
    let mut out = Vec::new();
    let mut push = |a: usize, b: usize, balanced: bool| {
        if b > a {
            out.push((src.get(a..b).unwrap_or(""), balanced));
        }
    };
    // `last`: the newest cut inside the open piece; up to there it is balanced.
    let (mut start, mut start_depth, mut low, mut last) = (0usize, 0i64, 0i64, 0usize);
    for &(end, d, line_low) in ends {
        low = low.min(line_low);
        let at_cut = d == depth;
        // Close a piece at a cut once it is big enough, and right before and after the parts above the cut depth.
        if (at_cut && (end - start >= PIECE || start_depth != depth)) || end == src.len() || (!at_cut && start_depth == depth && low < depth) {
            let balanced = start_depth == depth && at_cut && low >= depth;
            // What follows the last cut is not balanced, or one very long line: keep it apart.
            if start_depth == depth && last > start && (!balanced || end - last >= PIECE) {
                push(start, last, true);
                start = last;
            }
            push(start, end, balanced);
            (start, start_depth, low) = (end, d, d);
        }
        if at_cut {
            last = end;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{ae_mode, optional_groups, pieces};

    #[test]
    fn a_script_that_adds_a_built_in_control_set_gets_its_preset() {
        let (out, _) = ae_mode("n.addProperty(\"Pseudo/ADBE Trace Path\");\n", "x");
        let at = out.split_once("files: {\"Pseudo/ADBE Trace Path\":\"").and_then(|(_, r)| r.split_once('"')).unwrap().0;
        let preset: serde_json::Value = serde_json::from_slice(&std::fs::read(at).unwrap()).unwrap();
        assert_eq!(preset["effects"][0]["children"][1]["name"], "Loop");
        assert!(ae_mode("var a = 1;\n", "x").0.contains("files: {},"));
    }

    #[test]
    fn an_optional_group_takes_all_or_nothing() {
        assert_eq!(optional_groups(r"var r = /^([^<|]+)?(x)(a*)?$/i;"), r"var r = __opt(/^([^<|]+)?(x)(a*)?$/i, /^(?:(?=([^<|]+))\1)?(x)(?:(?=(a*))\3)?$/i);");
        for same in [r"/^(a)?(a|b+)?((c+))?(d+)(e+)??[(f+)?]\(g+\)?/", "/(a+)?b/", "/^(a+)?b/g", "a / (b+c)?1:2 / 3", "s = '(a+)?'", "// /(a+)?/"] {
            assert_eq!(optional_groups(same), same);
        }
    }

    #[test]
    fn maths_and_name() {
        let (out, stats) = ae_mode("var p = [2, 4] / 2 - [1, 1];\nvar s = 'a' + 1;\n", "aftereffects");
        assert!(out.contains("BridgeTalk.appName = \"aftereffects\""));
        let flat: String = out.split_whitespace().collect();
        assert!(flat.contains("varp=__sub(__div([2,4],2),[1,1]);"), "{out}");
        assert_eq!(stats.kept, 0);
    }

    #[test]
    fn use_strict_lines_are_dropped() {
        let (out, _) = ae_mode("function f() {\n    \"use strict\";\n    offset = 1;\n}\nvar s = \"use strict\";\n", "x");
        assert!(!out.contains("    \"use strict\";"), "{out}");
        assert!(out.contains("var s = \"use strict\";"), "{out}");
    }

    #[test]
    fn keyword_keeps_its_space() {
        let (out, _) = ae_mode("function f(a,b,c){return(a+c)/b}\n", "x");
        assert!(out.contains("return __div("), "{out}");
    }

    #[test]
    fn top_level_functions_are_cut_at_depth_zero() {
        // Decoded JSXBIN: plain top-level functions, few line ends at depth 0.
        let f = "function f() {\n  var p = [2, 4] / 2;\n  return p;\n}\n";
        let src = f.repeat(60_000);
        let (out, stats) = ae_mode(&src, "aftereffects");
        assert_eq!(stats.kept, 0, "{stats:?}");
        assert!(out.split_whitespace().collect::<String>().contains("varp=__div([2,4],2);"));
    }

    #[test]
    fn code_around_a_wrapped_library_is_converted_too() {
        // Most lines sit deep inside a wrapper; the plain functions before and after it are shallower.
        let around = "function f(v) {\n  return v / 4;\n}\n".repeat(200);
        let inside = "  a = b / 2;\n".repeat(20_000);
        let (out, stats) = ae_mode(&format!("{around}(function () {{\n(function () {{\n{inside}}})();\n}})();\n{around}"), "x");
        let flat: String = out.split_whitespace().collect();
        assert_eq!((flat.matches("return__div(v,4)").count(), flat.matches("a=__div(b,2)").count()), (400, 20_000), "{stats:?}");
    }

    #[test]
    fn wrapper_is_cut_inside() {
        let body = "  x = a / b; // ) not code\n  /* a\n b */\n  y = '}' + /[)]/.source;\n".repeat(30_000);
        let src = format!("(function (o) {{\n{body}}})(this);\n");
        let p = pieces(&src, None);
        assert!(p.len() > 2, "{}", p.len());
        assert_eq!(p.iter().map(|x| x.0).collect::<String>(), src);
        // Only the wrapper's first and last lines are kept as they are.
        assert_eq!(p.iter().filter(|x| !x.1).count(), 2);
        let (out, stats) = ae_mode(&src, "aftereffects");
        assert!(stats.kept <= 2, "{stats:?}");
        assert!(out.split_whitespace().collect::<String>().contains("x=__div(a,b);"));
    }
}
