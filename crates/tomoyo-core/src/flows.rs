//! Declarative Lightweight Action Pipelines (`flows.toml`) — Zero script runtime bloat!
//!
//! Users compose bounded multi-step action chains (e.g. Read Clipboard -> Single Line -> Paste,
//! or Screenshot -> OCR -> Translate) in portable `<sync_root>/flows.toml` or via Settings Center.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const MAX_FLOWS: usize = 32;
pub const MAX_FLOW_STEPS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowStepKind {
    ReadClipboard,
    CaptureRegion,
    CaptureOcr,
    CaptureTranslate,
    Trim,
    SingleLine,
    TrimLines,
    Uppercase,
    Lowercase,
    UrlEncode,
    Template,
    RegexReplace,
    LlmTransform,
    RunScript,
    McpCall,
    CopyText,
    PasteText,
    OpenUrl,
    OpenPath,
    LaunchTranslate,
    SaveNote,
    FillQuery,
    WindowLayout,
    IfContains,
    IfRegex,
    ElseBranch,
    Fallback,
    Toast,
}

impl FlowStepKind {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::ReadClipboard => "读取剪贴板",
            Self::CaptureRegion => "区域截图",
            Self::CaptureOcr => "截图并 OCR",
            Self::CaptureTranslate => "截图并翻译",
            Self::Trim => "首尾去空白",
            Self::SingleLine => "合并单行",
            Self::TrimLines => "去除空行",
            Self::Uppercase => "转大写",
            Self::Lowercase => "转小写",
            Self::UrlEncode => "URL 编码",
            Self::Template => "模板拼装",
            Self::RegexReplace => "正则提取/替换",
            Self::LlmTransform => "本地/AI 文本处理",
            Self::RunScript => "运行本地脚本",
            Self::McpCall => "调用 MCP 工具",
            Self::CopyText => "复制到剪贴板",
            Self::PasteText => "直贴回原窗口",
            Self::OpenUrl => "打开网页",
            Self::OpenPath => "打开路径",
            Self::LaunchTranslate => "多源翻译",
            Self::SaveNote => "存为本地备忘",
            Self::FillQuery => "预填启动器指令",
            Self::WindowLayout => "调整窗口布局",
            Self::IfContains => "条件：含关键词",
            Self::IfRegex => "条件：正则匹配",
            Self::ElseBranch => "否则分支",
            Self::Fallback => "空值/失败兜底",
            Self::Toast => "底部提示",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            Self::ReadClipboard => "Read Clipboard",
            Self::CaptureRegion => "Capture Region",
            Self::CaptureOcr => "Capture & OCR",
            Self::CaptureTranslate => "Capture & Translate",
            Self::Trim => "Trim",
            Self::SingleLine => "Single Line",
            Self::TrimLines => "Strip Blank Lines",
            Self::Uppercase => "Uppercase",
            Self::Lowercase => "Lowercase",
            Self::UrlEncode => "URL Encode",
            Self::Template => "Template",
            Self::RegexReplace => "Regex Replace",
            Self::LlmTransform => "Local / AI Transform",
            Self::RunScript => "Run Local Script",
            Self::McpCall => "Call MCP Tool",
            Self::CopyText => "Copy Text",
            Self::PasteText => "Paste to Window",
            Self::OpenUrl => "Open URL",
            Self::OpenPath => "Open Path",
            Self::LaunchTranslate => "Translate",
            Self::SaveNote => "Save Note",
            Self::FillQuery => "Fill Query",
            Self::WindowLayout => "Window Layout",
            Self::IfContains => "If Contains",
            Self::IfRegex => "If Regex",
            Self::ElseBranch => "Else Branch",
            Self::Fallback => "Fallback",
            Self::Toast => "Toast",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowStep {
    pub kind: FlowStepKind,
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub keyword: String,
    #[serde(default)]
    pub hotkey: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub pin_to_super_panel: bool,
    #[serde(default)]
    pub steps: Vec<FlowStep>,
}

impl WorkflowDef {
    pub fn has_llm_step(&self) -> bool {
        self.steps.iter().any(|s| s.kind == FlowStepKind::LlmTransform)
    }

    pub fn needs_background_worker(&self) -> bool {
        self.steps
            .iter()
            .any(|s| matches!(s.kind, FlowStepKind::LlmTransform | FlowStepKind::RunScript | FlowStepKind::McpCall))
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FlowsFile {
    #[serde(default)]
    flows: Vec<WorkflowDef>,
}

pub use crate::flows_llm::text_matches_keywords;

/// Concrete side effects produced by evaluating a declarative workflow pipeline.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FlowRunPlan {
    pub final_text: String,
    pub copy_text: Option<String>,
    /// Populated only by asynchronous native executors. Never serialized.
    pub copy_revision: Option<u32>,
    pub paste_after_hide: bool,
    pub open_url: Option<String>,
    pub open_path: Option<String>,
    pub launch_translate: Option<String>,
    pub capture_mode: Option<String>,
    pub save_note_title_body: Option<(String, String)>,
    pub fill_query: Option<String>,
    pub window_layout: Option<String>,
    pub toast: Option<String>,
    pub hide_window: bool,
}

pub fn flows_file_path() -> PathBuf {
    crate::sync_root_dir().join("flows.toml")
}

pub use crate::flows_llm::{default_workflows, pinned_super_panel_flows, write_flow_note};

pub fn sanitize_workflows(raw: Vec<WorkflowDef>) -> Vec<WorkflowDef> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for mut f in raw {
        let id = f.id.trim().to_ascii_lowercase();
        let name = f.name.trim().chars().take(48).collect::<String>();
        if id.is_empty() || name.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        f.id = id.chars().take(36).collect();
        f.name = name;
        f.keyword = f.keyword.trim().to_ascii_lowercase().chars().take(24).collect();
        let hk = f.hotkey.trim();
        f.hotkey = if !hk.is_empty() && crate::parse_hotkey(hk).is_some() { hk.to_string() } else { String::new() };
        f.description = f.description.trim().chars().take(120).collect();
        crate::flows_llm::upgrade_stock_capture(&mut f);
        f.steps.truncate(MAX_FLOW_STEPS);
        for s in &mut f.steps {
            s.value = s.value.chars().take(320).collect();
        }
        if f.steps.is_empty() {
            continue;
        }
        out.push(f);
        if out.len() >= MAX_FLOWS {
            break;
        }
    }
    out
}

pub fn load_or_init_flows() -> Vec<WorkflowDef> {
    let path = flows_file_path();
    if let Ok(raw) = std::fs::read_to_string(&path)
        && let Ok(parsed) = toml::from_str::<FlowsFile>(&raw) {
            return sanitize_workflows(parsed.flows);
        }
    let defs = default_workflows();
    let _ = save_flows(&defs);
    defs
}

pub fn save_flows(flows: &[WorkflowDef]) -> Result<Vec<WorkflowDef>, String> {
    let clean = sanitize_workflows(flows.to_vec());
    let path = flows_file_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("无法创建工作流目录: {e}"))?;
    }
    let body = toml::to_string_pretty(&FlowsFile { flows: clean.clone() })
        .map_err(|e| format!("序列化 flows.toml 失败: {e}"))?;
    std::fs::write(&path, body).map_err(|e| format!("写入 flows.toml 失败: {e}"))?;
    Ok(clean)
}

pub use crate::flows_eval::{
    find_matching_else, run_flow_pipeline, run_flow_pipeline_with_handlers,
    run_flow_pipeline_with_llm,
};

#[cfg(test)]
#[path = "flows_tests.rs"]
mod tests;
