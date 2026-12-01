//! Structured MAC address and IPv4 token normalization & scoring helpers for OCR post-processing.

fn parse_mac_at(chars: &[char], start: usize) -> Option<(usize, String)> {
    if start > 0 && chars[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    let mut idx = start;
    let mut octets = Vec::with_capacity(6);
    for part in 0..6 {
        if idx + 1 >= chars.len()
            || !chars[idx].is_ascii_hexdigit()
            || !chars[idx + 1].is_ascii_hexdigit()
        {
            return None;
        }
        octets.push(format!("{}{}", chars[idx], chars[idx + 1]));
        idx += 2;
        if part < 5 {
            while idx < chars.len() && chars[idx] == ' ' {
                idx += 1;
            }
            if idx >= chars.len() || !matches!(chars[idx], '-' | '·' | '—' | '－' | ':') {
                return None;
            }
            idx += 1;
            while idx < chars.len() && chars[idx] == ' ' {
                idx += 1;
            }
        }
    }
    if idx < chars.len() && chars[idx].is_ascii_alphanumeric() {
        return None;
    }
    Some((idx, octets.join("-")))
}

pub(crate) fn normalize_mac_addresses(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if let Some((end, mac)) = parse_mac_at(&chars, i) {
            out.push_str(&mac);
            i = end;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn parse_ipv4_at(chars: &[char], start: usize) -> Option<(usize, String)> {
    if start > 0 && (chars[start - 1].is_ascii_digit() || chars[start - 1] == '.') {
        return None;
    }
    let mut idx = start;
    let mut octets = Vec::with_capacity(4);
    for part in 0..4 {
        let d_start = idx;
        while idx < chars.len() && chars[idx].is_ascii_digit() && idx - d_start < 3 {
            idx += 1;
        }
        let len = idx - d_start;
        if len == 0 {
            return None;
        }
        if idx < chars.len() && chars[idx].is_ascii_digit() {
            return None;
        }
        let num_str: String = chars[d_start..idx].iter().collect();
        if len > 1 && num_str.starts_with('0') {
            return None;
        }
        let val: u16 = num_str.parse().ok()?;
        if val > 255 {
            return None;
        }
        octets.push(num_str);
        if part < 3 {
            while idx < chars.len() && chars[idx] == ' ' {
                idx += 1;
            }
            if idx >= chars.len() || !matches!(chars[idx], '.' | '，' | '．') {
                return None;
            }
            idx += 1;
            while idx < chars.len() && chars[idx] == ' ' {
                idx += 1;
            }
        }
    }
    if idx < chars.len() && chars[idx] == '.' {
        return None;
    }
    Some((idx, octets.join(".")))
}

pub(crate) fn normalize_ipv4_addresses(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if let Some((end, ip)) = parse_ipv4_at(&chars, i) {
            out.push_str(&ip);
            i = end;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

pub(crate) fn count_structured_hits(cleaned: &str) -> (usize, usize) {
    let chars: Vec<char> = cleaned.chars().collect();
    let (mut macs, mut ips, mut i) = (0, 0, 0);
    while i < chars.len() {
        if let Some((end, _)) = parse_mac_at(&chars, i) {
            macs += 1;
            i = end;
        } else if let Some((end, _)) = parse_ipv4_at(&chars, i) {
            ips += 1;
            i = end;
        } else {
            i += 1;
        }
    }
    (macs, ips)
}
