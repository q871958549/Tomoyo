//! CTC greedy decoding, character-span expansion, and cleaned-text alignment for PP-OCRv4.

pub(super) type RecDecodeOut = (String, f32, Vec<[f32; 2]>);

/// Decodes `[T, C]` CTC logits via greedy argmax, returning `(text, mean_conf, per_char_norm_xs)`.
pub fn ctc_greedy_decode_with_spans(
    logits: &[f32], steps: usize, norm_steps: f32, classes: usize, dict: &[String],
) -> RecDecodeOut {
    if steps == 0 || classes == 0 || logits.len() < steps * classes {
        return (String::new(), 0.0, Vec::new());
    }
    let denom = norm_steps.max(1.0);
    let mut raw_chars: Vec<(char, [f32; 2])> = Vec::new();
    let mut prev = 0usize;
    let mut conf_sum = 0.0f32;
    let mut conf_cnt = 0usize;
    let mut run_start = 0usize;
    let mut run_tok: Option<&str> = None;
    let flush_run = |out: &mut Vec<(char, [f32; 2])>, tok: &str, t0: usize, t1: usize| {
        let n = tok.chars().count().max(1);
        let x0 = (t0 as f32 / denom).clamp(0.0, 1.0);
        let x1 = ((t1 + 1) as f32 / denom).clamp(0.0, 1.0).max((x0 + 0.001).min(1.0));
        for (i, ch) in tok.chars().enumerate() {
            let a = x0 + (x1 - x0) * (i as f32 / n as f32);
            let b = x0 + (x1 - x0) * ((i + 1) as f32 / n as f32);
            out.push((ch, [a.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]));
        }
    };
    for t in 0..steps {
        let row = &logits[t * classes..(t + 1) * classes];
        let (mut best_i, mut best_v) = (0usize, f32::NEG_INFINITY);
        for (i, &v) in row.iter().enumerate() {
            if v > best_v { best_v = v; best_i = i; }
        }
        if best_i != prev {
            if let Some(tok) = run_tok.take() {
                flush_run(&mut raw_chars, tok, run_start, t.saturating_sub(1));
            }
            if best_i != 0 && let Some(tok) = dict.get(best_i) {
                run_start = t;
                run_tok = Some(tok.as_str());
                conf_sum += best_v;
                conf_cnt += 1;
            }
        }
        prev = best_i;
    }
    if let Some(tok) = run_tok.take() {
        flush_run(&mut raw_chars, tok, run_start, steps - 1);
    }
    let first = raw_chars.iter().position(|(c, _)| !c.is_whitespace()).unwrap_or(raw_chars.len());
    let last = raw_chars.iter().rposition(|(c, _)| !c.is_whitespace()).map(|i| i + 1).unwrap_or(first);
    let trimmed = &raw_chars[first..last];
    let text: String = trimmed.iter().map(|(c, _)| *c).collect();
    let xs: Vec<[f32; 2]> = trimmed.iter().map(|(_, p)| *p).collect();
    let mean_conf = if conf_cnt > 0 { conf_sum / conf_cnt as f32 } else { 0.0 };
    (text, mean_conf, xs)
}

fn char_width_weight(c: char) -> f32 {
    if c.is_whitespace() { 0.55 }
    else if matches!(c, '\u{3000}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}') { 1.9 }
    else if c.is_ascii_uppercase() { 1.15 }
    else { 0.95 }
}

pub(crate) fn expand_ctc_char_spans(text: &str, peaks: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    if n == 0 || peaks.len() != n { return peaks.to_vec(); }
    let w: Vec<f32> = chars.iter().map(|&c| char_width_weight(c)).collect();
    let c: Vec<f32> = peaks.iter().map(|p| 0.5 * (p[0] + p[1])).collect();
    if n == 1 {
        let half = (0.5 * (peaks[0][1] - peaks[0][0])).clamp(0.28, 0.45);
        return vec![[(c[0] - half).max(0.0), (c[0] + half).min(1.0)]];
    }
    let mut ratios: Vec<f32> = (0..n - 1)
        .map(|i| (c[i + 1] - c[i]).max(0.002) / (0.5 * (w[i] + w[i + 1])))
        .collect();
    ratios.sort_by(|a, b| a.total_cmp(b));
    let unit_w = ratios[ratios.len() / 2];
    let half: Vec<f32> = (0..n).map(|i| (0.54 * w[i] * unit_w).max(0.5 * (peaks[i][1] - peaks[i][0]))).collect();
    let mut l: Vec<f32> = (0..n).map(|i| (c[i] - half[i]).max(0.0)).collect();
    let mut r: Vec<f32> = (0..n).map(|i| (c[i] + half[i]).min(1.0)).collect();
    for i in 0..n - 1 {
        let mid = ((c[i] * w[i + 1] + c[i + 1] * w[i]) / (w[i] + w[i + 1])).clamp(0.0, 1.0);
        if (c[i + 1] - c[i]) <= (half[i] + half[i + 1]) * 1.35 {
            r[i] = mid;
            l[i + 1] = mid;
        } else {
            r[i] = r[i].min(mid);
            l[i + 1] = l[i + 1].max(mid);
        }
    }
    (0..n).map(|i| {
        let a = l[i].clamp(0.0, 1.0);
        let b = r[i].clamp(0.0, 1.0).max((a + 0.001).min(1.0));
        [a, b]
    }).collect()
}

pub(super) fn align_char_xs_to_cleaned(raw: &str, raw_xs: &[[f32; 2]], clean: &str) -> Vec<[f32; 2]> {
    if raw_xs.len() != raw.chars().count() || clean.is_empty() { return Vec::new(); }
    let mut out = Vec::with_capacity(clean.chars().count());
    let mut ri = raw.chars().zip(raw_xs.iter().copied());
    for cc in clean.chars() {
        let mut found = None;
        for (rc, rx) in ri.by_ref() {
            if rc == cc { found = Some(rx); break; }
        }
        match found {
            Some(rx) => out.push(rx),
            None => return Vec::new(),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::load_ppocr_dict;
    use super::*;

    #[test]
    fn ctc_decode_handles_blanks_repeats_and_trailing_space() {
        let tmp = std::env::temp_dir().join(format!("tomoyo_ppdict_{}.txt", std::process::id()));
        std::fs::write(&tmp, "电\n子\n烟\n").unwrap();
        let dict = load_ppocr_dict(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(dict.as_slice(), ["", "电", "子", "烟", " "]);

        let seq = [1usize, 1, 0, 2, 3, 0, 4];
        let c = dict.len();
        let mut logits = vec![0.05f32; seq.len() * c];
        for (t, &idx) in seq.iter().enumerate() {
            logits[t * c + idx] = 0.92;
        }
        let (txt, conf, xs) = ctc_greedy_decode_with_spans(&logits, seq.len(), seq.len() as f32, c, &dict);
        assert_eq!(txt, "电子烟");
        assert!(conf > 0.9);
        assert_eq!(xs.len(), 3);
        assert!(xs[0][0] < xs[1][0] && xs[1][0] < xs[2][0]);
        assert!(xs[0][0] >= 0.0 && xs[2][1] <= 1.0);
        let (_, _, comp) = ctc_greedy_decode_with_spans(&logits, seq.len(), 5.0, c, &dict);
        assert!(comp[2][1] > xs[2][1], "norm_steps < valid_steps removes right-pad compression");
        let aligned = align_char_xs_to_cleaned("电 子烟", &[xs[0], [0.25, 0.3], xs[1], xs[2]], "电子烟");
        assert_eq!(aligned.len(), 3);
        let spikes = expand_ctc_char_spans("缩放与拖拽防抖", &[
            [0.091, 0.121], [0.212, 0.242], [0.333, 0.364], [0.455, 0.485],
            [0.576, 0.606], [0.727, 0.758], [0.848, 0.879],
        ]);
        assert!(spikes[0][0] < 0.06 && spikes[6][1] > 0.90, "outer glyphs expand past 3px CTC spike");
        assert!((spikes[0][1] - spikes[1][0]).abs() < 1e-4, "adjacent chars touch seamlessly");
        let icon_off = expand_ctc_char_spans("已修复", &[[0.429, 0.476], [0.619, 0.667], [0.762, 0.810]]);
        assert!(icon_off[0][0] > 0.32, "offset box must not stretch onto leading icon");
    }
}
