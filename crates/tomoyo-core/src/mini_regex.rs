//! Zero-dependency, step-bounded mini regex extractor & replacer for `flows.toml`.
//!
//! Avoids pulling `regex` / `regex-automata` (~1 MB) into the micro-kernel binary while
//! enforcing a strict step cap (`MAX_STEPS`) to remain immune to ReDoS backtracking.
//!
//! Supported rule syntax:
//! - `/pattern/replacement/flags` (`g` global, `i` case-insensitive, `m` multiline, `e` extract-only)
//! - `pattern => replacement` (defaults to global; supports leading `(?i)`, `(?m)`, `(?e)`)
//! - bare `pattern` (extract-all `$0` joined by `\n`)

const MAX_STEPS: usize = 25_000;
const MAX_GROUPS: usize = 10; // $0..$9
type Caps = [Option<(usize, usize)>; MAX_GROUPS];
type MatchState = (usize, Caps);

#[derive(Clone)]
enum Atom { Literal(char), Any, Class { items: Vec<ClassItem>, negated: bool }, AnchorStart, AnchorEnd, WordBoundary(bool), Group { alts: Vec<Vec<Node>>, cap: Option<usize> } }
#[derive(Clone)]
enum ClassItem { Char(char), Range(char, char), Digit, NonDigit, Word, NonWord, Space, NonSpace }
#[derive(Clone)]
struct Node { atom: Atom, min: usize, max: Option<usize>, lazy: bool }
#[derive(Clone, Copy)]
struct Flags { global: bool, icase: bool, multiline: bool, extract: bool }
struct Parser<'a> { chars: Vec<char>, pos: usize, next_cap: usize, _src: &'a str }

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self { Self { chars: src.chars().collect(), pos: 0, next_cap: 1, _src: src } }
    fn peek(&self) -> Option<char> { self.chars.get(self.pos).copied() }
    fn bump(&mut self) -> Option<char> { let c = self.peek()?; self.pos += 1; Some(c) }

    fn parse_alts(&mut self, stop_paren: bool) -> Result<Vec<Vec<Node>>, String> {
        let mut alts = vec![self.parse_seq(stop_paren)?];
        while self.peek() == Some('|') {
            self.bump();
            alts.push(self.parse_seq(stop_paren)?);
        }
        if stop_paren {
            if self.bump() != Some(')') { return Err("正则缺少右括号 ')'".into()); }
        } else if self.pos < self.chars.len() {
            return Err("正则包含多余的右括号 ')'".into());
        }
        Ok(alts)
    }

    fn parse_seq(&mut self, stop_paren: bool) -> Result<Vec<Node>, String> {
        let mut out = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || (stop_paren && c == ')') { break; }
            if !stop_paren && c == ')' { break; }
            let atom = self.parse_atom()?;
            let (min, max, lazy) = self.parse_quant()?;
            out.push(Node { atom, min, max, lazy });
        }
        Ok(out)
    }

    fn parse_escape_class(c: char) -> Option<ClassItem> {
        Some(match c {
            'd' => ClassItem::Digit, 'D' => ClassItem::NonDigit,
            'w' => ClassItem::Word,  'W' => ClassItem::NonWord,
            's' => ClassItem::Space, 'S' => ClassItem::NonSpace,
            _ => return None,
        })
    }

    fn parse_escape_char(c: char) -> char {
        match c { 'n' => '\n', 'r' => '\r', 't' => '\t', other => other }
    }

    fn parse_atom(&mut self) -> Result<Atom, String> {
        let c = self.bump().ok_or_else(|| "正则意外结束".to_string())?;
        Ok(match c {
            '.' => Atom::Any,
            '^' => Atom::AnchorStart,
            '$' => Atom::AnchorEnd,
            '\\' => {
                let e = self.bump().ok_or_else(|| "正则末尾存在孤立 '\\'".to_string())?;
                if e == 'b' { Atom::WordBoundary(false) }
                else if e == 'B' { Atom::WordBoundary(true) }
                else if let Some(ci) = Self::parse_escape_class(e) { Atom::Class { items: vec![ci], negated: false } }
                else { Atom::Literal(Self::parse_escape_char(e)) }
            }
            '[' => self.parse_char_class()?,
            '(' => {
                let non_cap = self.peek() == Some('?') && self.chars.get(self.pos + 1) == Some(&':');
                let cap = if non_cap { self.pos += 2; None } else if self.next_cap < MAX_GROUPS { let id = self.next_cap; self.next_cap += 1; Some(id) } else { None };
                let alts = self.parse_alts(true)?;
                Atom::Group { alts, cap }
            }
            '*' | '+' | '?' | ')' => return Err(format!("正则语法错误：意外的 '{c}'")),
            lit => Atom::Literal(lit),
        })
    }

    fn parse_class_unit(&mut self) -> Result<(Option<char>, ClassItem), String> {
        let c = self.bump().ok_or_else(|| "字符类缺少 ']'".to_string())?;
        if c == '\\' {
            let e = self.bump().ok_or_else(|| "字符类末尾存在孤立 '\\'".to_string())?;
            if let Some(ci) = Self::parse_escape_class(e) { return Ok((None, ci)); }
            let ch = Self::parse_escape_char(e);
            Ok((Some(ch), ClassItem::Char(ch)))
        } else {
            Ok((Some(c), ClassItem::Char(c)))
        }
    }

    fn parse_char_class(&mut self) -> Result<Atom, String> {
        let negated = if self.peek() == Some('^') { self.bump(); true } else { false };
        let mut items = Vec::new();
        while let Some(c) = self.peek() {
            if c == ']' && !items.is_empty() { self.bump(); return Ok(Atom::Class { items, negated }); }
            let (first_ch, first_item) = self.parse_class_unit()?;
            if let Some(start) = first_ch && self.peek() == Some('-') && self.chars.get(self.pos + 1).is_some_and(|&nx| nx != ']') {
                self.bump();
                let (end_ch, end_item) = self.parse_class_unit()?;
                if let Some(end) = end_ch { items.push(ClassItem::Range(start, end)); }
                else { items.push(first_item); items.push(ClassItem::Char('-')); items.push(end_item); }
            } else {
                items.push(first_item);
            }
        }
        Err("字符类缺少右括号 ']'".into())
    }

    fn parse_digits(&mut self) -> Option<usize> {
        let start = self.pos;
        let mut val = 0usize;
        while let Some(c) = self.peek() && c.is_ascii_digit() {
            val = val.saturating_mul(10).saturating_add((c as u8 - b'0') as usize);
            self.bump();
        }
        (self.pos > start).then_some(val)
    }

    fn parse_quant(&mut self) -> Result<(usize, Option<usize>, bool), String> {
        let (min, max) = match self.peek() {
            Some('*') => { self.bump(); (0, None) }
            Some('+') => { self.bump(); (1, None) }
            Some('?') => { self.bump(); (0, Some(1)) }
            Some('{') => {
                let save = self.pos;
                self.bump();
                if let Some(m) = self.parse_digits() {
                    if self.peek() == Some('}') { self.bump(); (m.min(128), Some(m.min(128))) }
                    else if self.peek() == Some(',') {
                        self.bump();
                        let mx = self.parse_digits().map(|n| n.min(128));
                        if self.bump() != Some('}') { return Err("量词缺少 '}'".into()); }
                        (m.min(128), mx.map(|n| n.max(m.min(128))))
                    } else { self.pos = save; return Ok((1, Some(1), false)); }
                } else { self.pos = save; return Ok((1, Some(1), false)); }
            }
            _ => return Ok((1, Some(1), false)),
        };
        let lazy = if self.peek() == Some('?') { self.bump(); true } else { false };
        Ok((min, max, lazy))
    }
}

fn eq_char(a: char, b: char, icase: bool) -> bool { if icase { a.eq_ignore_ascii_case(&b) } else { a == b } }
fn is_word_char(c: char) -> bool { c.is_ascii_alphanumeric() || c == '_' }
fn match_class_item(item: &ClassItem, c: char, icase: bool) -> bool {
    match *item {
        ClassItem::Char(x) => eq_char(c, x, icase),
        ClassItem::Range(a, b) => if icase { let lc = c.to_ascii_lowercase(); lc >= a.to_ascii_lowercase() && lc <= b.to_ascii_lowercase() } else { c >= a && c <= b },
        ClassItem::Digit => c.is_ascii_digit(), ClassItem::NonDigit => !c.is_ascii_digit(),
        ClassItem::Word => is_word_char(c), ClassItem::NonWord => !is_word_char(c),
        ClassItem::Space => c.is_whitespace(), ClassItem::NonSpace => !c.is_whitespace(),
    }
}

struct Matcher<'a> { text: &'a [char], flags: Flags, steps: usize }
impl<'a> Matcher<'a> {
    fn tick(&mut self) -> bool { self.steps += 1; self.steps <= MAX_STEPS }
    fn match_atom(&mut self, atom: &Atom, pos: usize, caps: &mut Caps) -> Vec<MatchState> {
        let mut res = Vec::new();
        match atom {
            Atom::Literal(ch) => if let Some(&c) = self.text.get(pos) && eq_char(c, *ch, self.flags.icase) { res.push((pos + 1, *caps)); },
            Atom::Any => if let Some(&c) = self.text.get(pos) && c != '\n' { res.push((pos + 1, *caps)); },
            Atom::Class { items, negated } => if let Some(&c) = self.text.get(pos) && items.iter().any(|i| match_class_item(i, c, self.flags.icase)) != *negated { res.push((pos + 1, *caps)); },
            Atom::AnchorStart => if pos == 0 || (self.flags.multiline && self.text.get(pos.wrapping_sub(1)) == Some(&'\n')) { res.push((pos, *caps)); },
            Atom::AnchorEnd => if pos == self.text.len() || (self.flags.multiline && self.text.get(pos) == Some(&'\n')) { res.push((pos, *caps)); },
            Atom::WordBoundary(neg) => { let (l, r) = (pos > 0 && self.text.get(pos - 1).is_some_and(|&c| is_word_char(c)), self.text.get(pos).is_some_and(|&c| is_word_char(c))); if (l != r) != *neg { res.push((pos, *caps)); } }
            Atom::Group { alts, cap } => for alt in alts { for (end, mut inner) in self.match_seq(alt, 0, pos, *caps) { if let Some(id) = *cap && id < MAX_GROUPS { inner[id] = Some((pos, end)); } res.push((end, inner)); } },
        }
        res
    }

    fn match_seq(&mut self, nodes: &[Node], idx: usize, pos: usize, caps: Caps) -> Vec<MatchState> {
        if !self.tick() { return Vec::new(); }
        let Some(node) = nodes.get(idx) else { return vec![(pos, caps)]; };
        let mut states = vec![(pos, caps)];
        let mut all_counts: Vec<MatchState> = Vec::new();
        let max_rep = node.max.unwrap_or(self.text.len().saturating_sub(pos) + 1);
        for count in 0..=max_rep {
            if !self.tick() { break; }
            if count >= node.min { all_counts.extend(states.iter().copied()); }
            if count == max_rep || states.is_empty() { break; }
            let mut next = Vec::new();
            for (p, mut c) in states {
                for (np, nc) in self.match_atom(&node.atom, p, &mut c) {
                    if np == p && count >= node.min { continue; }
                    if !next.iter().any(|(ep, _)| *ep == np) { next.push((np, nc)); }
                }
            }
            states = next;
        }
        if !node.lazy { all_counts.reverse(); }
        for (p, c) in all_counts {
            let tail = self.match_seq(nodes, idx + 1, p, c);
            if !tail.is_empty() { return tail; }
        }
        Vec::new()
    }
}

fn split_slash_rule(spec: &str) -> Option<(String, String, String)> {
    let chars: Vec<char> = spec.chars().collect();
    if chars.first() != Some(&'/') { return None; }
    let (mut parts, mut cur, mut esc, mut i) = (Vec::new(), String::new(), false, 1usize);
    while i < chars.len() {
        let c = chars[i];
        if esc { cur.push('\\'); cur.push(c); esc = false; }
        else if c == '\\' { esc = true; }
        else if c == '/' { parts.push(std::mem::take(&mut cur)); if parts.len() == 2 { i += 1; break; } }
        else { cur.push(c); }
        i += 1;
    }
    if parts.len() != 2 { return None; }
    Some((parts.remove(0), parts.remove(0), chars[i..].iter().collect()))
}

fn parse_rule(spec: &str) -> Result<(String, String, Flags), String> {
    let s = spec.trim();
    if s.is_empty() { return Err("正则规则为空".into()); }
    if let Some((pat, rep, fl)) = split_slash_rule(s) {
        let f = Flags { global: fl.contains('g'), icase: fl.contains('i'), multiline: fl.contains('m'), extract: fl.contains('e') };
        let r = if f.extract && rep.is_empty() { "$0".into() } else { rep };
        return Ok((pat, r, f));
    }
    if let Some((mut pat, rep)) = s.split_once("=>") {
        pat = pat.trim();
        let mut f = Flags { global: true, icase: false, multiline: false, extract: false };
        while let Some(rest) = pat.strip_prefix("(?") {
            let Some(end) = rest.find(')') else { break; };
            let mod_s = &rest[..end];
            if mod_s.is_empty() || !mod_s.chars().all(|c| matches!(c, 'i' | 'm' | 'e')) { break; }
            f.icase |= mod_s.contains('i'); f.multiline |= mod_s.contains('m'); f.extract |= mod_s.contains('e');
            pat = rest[end + 1..].trim_start();
        }
        return Ok((pat.to_string(), rep.trim().to_string(), f));
    }
    Ok((s.to_string(), "$0".into(), Flags { global: true, icase: false, multiline: false, extract: true }))
}

fn render_replacement(rep: &str, text: &[char], caps: &Caps) -> String {
    let chars: Vec<char> = rep.chars().collect();
    let (mut out, mut i) = (String::new(), 0usize);
    while i < chars.len() {
        let c = chars[i];
        if c == '$' && let Some(&nx) = chars.get(i + 1) {
            if nx == '$' { out.push('$'); i += 2; continue; }
            if nx == '&' { if let Some((a, b)) = caps[0] { out.extend(&text[a..b]); } i += 2; continue; }
            if nx.is_ascii_digit() {
                let idx = (nx as u8 - b'0') as usize;
                if let Some((a, b)) = caps.get(idx).copied().flatten() { out.extend(&text[a..b]); }
                i += 2; continue;
            }
        } else if c == '\\' && let Some(&nx) = chars.get(i + 1) {
            out.push(match nx { 'n' => '\n', 't' => '\t', 'r' => '\r', other => other });
            i += 2; continue;
        }
        out.push(c); i += 1;
    }
    out
}

/// Applies a bounded mini-regex extract or replace rule to `input`.
pub fn apply_mini_regex_rule(rule_spec: &str, input: &str) -> Result<String, String> {
    let (pat, rep, flags) = parse_rule(rule_spec)?;
    let alts = Parser::new(&pat).parse_alts(false)?;
    let root = vec![Node { atom: Atom::Group { alts, cap: Some(0) }, min: 1, max: Some(1), lazy: false }];
    let chars: Vec<char> = input.chars().collect();
    let (mut out, mut extracted, mut pos, mut matched_any) = (String::new(), Vec::new(), 0usize, false);

    while pos <= chars.len() {
        let mut m = Matcher { text: &chars, flags, steps: 0 };
        let hit = m.match_seq(&root, 0, pos, [None; MAX_GROUPS]).into_iter().next();
        if let Some((end, caps)) = hit {
            matched_any = true;
            let rendered = render_replacement(&rep, &chars, &caps);
            if flags.extract { extracted.push(rendered); } else { out.push_str(&rendered); }
            if !flags.global { if !flags.extract { out.extend(&chars[end..]); } break; }
            if end == pos {
                if let Some(&c) = chars.get(pos) && !flags.extract { out.push(c); }
                pos += 1;
            } else { pos = end; }
        } else {
            if let Some(&c) = chars.get(pos) && !flags.extract { out.push(c); }
            pos += 1;
        }
        if matched_any && !flags.global { break; }
    }
    Ok(if flags.extract { extracted.join("\n") } else { out })
}

fn parse_match_spec(spec: &str) -> Result<(bool, String, Flags), String> {
    let raw = spec.trim();
    let (negated, s) = match raw.strip_prefix('!') {
        Some(rest) => (true, rest.trim()),
        None => (false, raw),
    };
    if s.is_empty() { return Err("正则规则为空".into()); }
    if let Some((pat, _, fl)) = split_slash_rule(s) {
        return Ok((negated, pat, Flags { global: false, icase: fl.contains('i'), multiline: fl.contains('m'), extract: true }));
    }
    if let Some(rest) = s.strip_prefix('/') {
        let chars: Vec<char> = rest.chars().collect();
        let mut last_slash = None;
        let mut esc = false;
        for (i, &c) in chars.iter().enumerate() {
            if esc { esc = false; continue; }
            if c == '\\' { esc = true; continue; }
            if c == '/' { last_slash = Some(i); }
        }
        if let Some(idx) = last_slash {
            let fl: String = chars[idx + 1..].iter().collect();
            if fl.chars().all(|c| matches!(c, 'g' | 'i' | 'm' | 'e')) {
                let pat: String = chars[..idx].iter().collect();
                return Ok((negated, pat, Flags { global: false, icase: fl.contains('i'), multiline: fl.contains('m'), extract: true }));
            }
        }
    }
    let mut pat = s;
    let mut f = Flags { global: false, icase: false, multiline: false, extract: true };
    while let Some(rest) = pat.strip_prefix("(?") {
        let Some(end) = rest.find(')') else { break; };
        let mod_s = &rest[..end];
        if mod_s.is_empty() || !mod_s.chars().all(|c| matches!(c, 'i' | 'm' | 'e')) { break; }
        f.icase |= mod_s.contains('i'); f.multiline |= mod_s.contains('m');
        pat = rest[end + 1..].trim_start();
    }
    Ok((negated, pat.to_string(), f))
}

/// Tests whether `input` matches a step-bounded mini-regex rule (supports optional leading `!` negation).
pub fn mini_regex_is_match(rule_spec: &str, input: &str) -> Result<bool, String> {
    let (negated, pat, flags) = parse_match_spec(rule_spec)?;
    let alts = Parser::new(&pat).parse_alts(false)?;
    let root = vec![Node { atom: Atom::Group { alts, cap: Some(0) }, min: 1, max: Some(1), lazy: false }];
    let chars: Vec<char> = input.chars().collect();
    let mut matched = false;
    for pos in 0..=chars.len() {
        let mut m = Matcher { text: &chars, flags, steps: 0 };
        if !m.match_seq(&root, 0, pos, [None; MAX_GROUPS]).is_empty() {
            matched = true;
            break;
        }
    }
    Ok(matched ^ negated)
}

#[cfg(test)]
#[path = "mini_regex_tests.rs"]
mod tests;
