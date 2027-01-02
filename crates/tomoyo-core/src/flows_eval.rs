//! Pipeline evaluation helpers for `flows.toml` workflows.

use crate::flows::{FlowRunPlan, FlowStep, FlowStepKind, WorkflowDef, MAX_FLOW_STEPS};
use chrono::Local;

/// Finds the matching `ElseBranch` after an `IfContains` / `IfRegex` step before the next `If*`.
pub fn find_matching_else(steps: &[FlowStep], if_idx: usize) -> Option<usize> {
    for (j, st) in steps.iter().enumerate().skip(if_idx + 1) {
        if matches!(st.kind, FlowStepKind::IfContains | FlowStepKind::IfRegex) {
            return None;
        }
        if st.kind == FlowStepKind::ElseBranch {
            return Some(j);
        }
    }
    None
}

fn percent_encode_uri(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else if *b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub(crate) fn gen_flow_uuid() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let mut h1 = RandomState::new().build_hasher();
    let mut h2 = RandomState::new().build_hasher();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    h1.write_u64(seq);
    h2.write_u64(seq.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let a = h1.finish();
    let b = h2.finish();
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        (a >> 32) as u32,
        (a >> 16) as u16,
        (a as u16) & 0x0FFF,
        (((b >> 48) as u16) & 0x3FFF) | 0x8000,
        b & 0x0000_FFFF_FFFF_FFFF
    )
}

pub(crate) fn expand_flow_vars(tpl: &str, text: &str, input: &str, clip: &str) -> String {
    let now = Local::now();
    let mut out = tpl
        .replace("{{text_json}}", &serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into()))
        .replace("{{input_json}}", &serde_json::to_string(input).unwrap_or_else(|_| "\"\"".into()))
        .replace("{{clipboard_json}}", &serde_json::to_string(clip).unwrap_or_else(|_| "\"\"".into()))
        .replace("{{text}}", text)
        .replace("{{input}}", input)
        .replace("{{clipboard}}", clip)
        .replace("{{date}}", &now.format("%Y-%m-%d").to_string())
        .replace("{{datetime}}", &now.format("%Y-%m-%d %H:%M:%S").to_string())
        .replace("{{unix}}", &now.timestamp().to_string());
    if out.contains("{{uuid}}") {
        out = out.replace("{{uuid}}", &gen_flow_uuid());
    }
    out
}

/// Evaluates all pure transforms in a workflow and returns the concrete `FlowRunPlan`.
pub fn run_flow_pipeline(flow: &WorkflowDef, input: &str, clipboard: &str) -> FlowRunPlan {
    run_flow_pipeline_with_llm(flow, input, clipboard, |_, txt| Ok(txt.to_string()))
        .unwrap_or_default()
}

/// Evaluates a workflow pipeline including optional `LlmTransform` and `RunScript` steps.
pub fn run_flow_pipeline_with_llm<F>(
    flow: &WorkflowDef,
    input: &str,
    clipboard: &str,
    mut llm_fn: F,
) -> Result<FlowRunPlan, String>
where
    F: FnMut(&str, &str) -> Result<String, String>,
{
    let scripts_dir = crate::data_dir().join("scripts");
    run_flow_pipeline_with_handlers(flow, input, clipboard, &mut llm_fn, |spec, txt, clip| {
        crate::run_script_text_transform_in(
            &scripts_dir,
            spec,
            txt,
            clip,
            std::time::Duration::from_millis(3_000),
        )
    })
}

pub fn run_flow_pipeline_with_handlers<F, S>(
    flow: &WorkflowDef,
    input: &str,
    clipboard: &str,
    mut llm_fn: F,
    mut script_fn: S,
) -> Result<FlowRunPlan, String>
where
    F: FnMut(&str, &str) -> Result<String, String>,
    S: FnMut(&str, &str, &str) -> Result<String, String>,
{
    let mut text = if !input.trim().is_empty() {
        input.trim().to_string()
    } else {
        clipboard.to_string()
    };
    let mut plan = FlowRunPlan { hide_window: true, ..Default::default() };
    let steps = &flow.steps[..flow.steps.len().min(MAX_FLOW_STEPS)];
    let has_fallback = steps.iter().any(|s| s.kind == FlowStepKind::Fallback);
    let (mut skip_until, mut last_if_matched, mut last_step_err) = (None::<usize>, None::<bool>, None::<String>);

    for (i, step) in steps.iter().enumerate() {
        if let Some(target) = skip_until {
            if i < target && !(step.kind == FlowStepKind::Fallback && last_step_err.is_some()) {
                continue;
            }
            skip_until = None;
        }
        match step.kind {
            FlowStepKind::ReadClipboard => if input.trim().is_empty() { text = clipboard.to_string(); },
            FlowStepKind::CaptureRegion => plan.capture_mode = Some("region".into()),
            FlowStepKind::CaptureOcr => plan.capture_mode = Some("ocr".into()),
            // The asynchronous capture hands off to a different process. No
            // following step can consume a translation that does not exist yet.
            FlowStepKind::CaptureTranslate => {
                plan.capture_mode = Some("translate".into());
                text.clear();
                break;
            }
            FlowStepKind::Trim => text = text.trim().to_string(),
            FlowStepKind::SingleLine => text = text.split_whitespace().collect::<Vec<_>>().join(" "),
            FlowStepKind::TrimLines => {
                text = text.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect::<Vec<_>>().join("\n");
            }
            FlowStepKind::Uppercase => text = text.to_uppercase(),
            FlowStepKind::Lowercase => text = text.to_lowercase(),
            FlowStepKind::UrlEncode => text = percent_encode_uri(&text),
            FlowStepKind::Template => text = expand_flow_vars(&step.value, &text, input, clipboard),
            FlowStepKind::RegexReplace => {
                let spec = expand_flow_vars(&step.value, &text, input, clipboard);
                match crate::apply_mini_regex_rule(&spec, &text) {
                    Ok(out) => { text = out; last_step_err = None; }
                    Err(e) if has_fallback => { last_step_err = Some(e); }
                    Err(e) => return Err(e),
                }
            }
            FlowStepKind::LlmTransform => {
                let prompt = expand_flow_vars(&step.value, &text, input, clipboard);
                match llm_fn(&prompt, &text) {
                    Ok(out) => { text = out; last_step_err = None; }
                    Err(e) if has_fallback => { last_step_err = Some(e); }
                    Err(e) => return Err(e),
                }
            }
            FlowStepKind::RunScript => {
                let spec = expand_flow_vars(&step.value, &text, input, clipboard);
                match script_fn(&spec, &text, clipboard) {
                    Ok(out) => { text = out; last_step_err = None; }
                    Err(e) if has_fallback => { last_step_err = Some(e); }
                    Err(e) => return Err(e),
                }
            }
            FlowStepKind::McpCall => {
                let spec = expand_flow_vars(&step.value, &text, input, clipboard);
                match crate::call_mcp_flow_spec_at(&crate::mcp_config_path(), &spec, &text) {
                    Ok(out) => { text = out; last_step_err = None; }
                    Err(e) if has_fallback => { last_step_err = Some(e); }
                    Err(e) => return Err(e),
                }
            }
            FlowStepKind::IfContains | FlowStepKind::IfRegex => {
                let matched = if step.kind == FlowStepKind::IfContains {
                    crate::flows_llm::text_matches_keywords(&text, &step.value)
                } else {
                    let rule = expand_flow_vars(&step.value, &text, input, clipboard);
                    match crate::mini_regex_is_match(&rule, &text) {
                        Ok(hit) => hit,
                        Err(e) if has_fallback => { last_step_err = Some(e); false }
                        Err(e) => return Err(e),
                    }
                };
                last_if_matched = Some(matched);
                if let Some(else_idx) = find_matching_else(steps, i) {
                    if !matched { skip_until = Some(else_idx); }
                } else if !matched && steps.get(i + 1).is_some_and(|n| n.kind != FlowStepKind::Fallback) {
                    skip_until = Some(i + 2);
                }
            }
            FlowStepKind::ElseBranch => {
                let cond_true = last_if_matched.take().unwrap_or(false);
                if cond_true {
                    if step.value.trim().is_empty()
                        && steps.get(i + 1).is_some_and(|n| n.kind != FlowStepKind::Fallback)
                    {
                        skip_until = Some(i + 2);
                    }
                } else if !step.value.trim().is_empty() {
                    text = expand_flow_vars(&step.value, &text, input, clipboard);
                }
            }
            FlowStepKind::Fallback => {
                skip_until = None;
                if last_step_err.take().is_some() || text.trim().is_empty() {
                    text = expand_flow_vars(&step.value, &text, input, clipboard);
                }
            }
            FlowStepKind::CopyText => plan.copy_text = Some(text.clone()),
            FlowStepKind::PasteText => {
                plan.copy_text = Some(text.clone());
                plan.paste_after_hide = true;
            }
            FlowStepKind::OpenUrl => {
                let u = expand_flow_vars(&step.value, &text, input, clipboard);
                if crate::is_safe_http_url(&u) { plan.open_url = Some(u); }
            }
            FlowStepKind::OpenPath => {
                let p = expand_flow_vars(&step.value, &text, input, clipboard);
                if !p.trim().is_empty() { plan.open_path = Some(p); }
            }
            FlowStepKind::LaunchTranslate => {
                plan.launch_translate = Some(if step.value.trim().is_empty() {
                    text.clone()
                } else {
                    expand_flow_vars(&step.value, &text, input, clipboard)
                });
            }
            FlowStepKind::SaveNote => {
                let title_raw = if step.value.trim().is_empty() {
                    text.lines().next().unwrap_or("工作流备忘").trim().chars().take(32).collect()
                } else {
                    expand_flow_vars(&step.value, &text, input, clipboard)
                };
                if !text.trim().is_empty() { plan.save_note_title_body = Some((title_raw, text.clone())); }
            }
            FlowStepKind::FillQuery => {
                plan.fill_query = Some(expand_flow_vars(&step.value, &text, input, clipboard));
                plan.hide_window = false;
            }
            FlowStepKind::WindowLayout => {
                let p = expand_flow_vars(&step.value, &text, input, clipboard).trim().to_ascii_lowercase();
                plan.window_layout = Some(if p.is_empty() { "center".into() } else { p });
            }
            FlowStepKind::Toast => plan.toast = Some(expand_flow_vars(&step.value, &text, input, clipboard)),
        }
    }
    plan.final_text = text;
    Ok(plan)
}
