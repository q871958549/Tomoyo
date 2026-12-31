//! Official Tomoyo Protocol v3 Plugin: Native Screenshot, Annotations, Pin-to-Desktop & Recording.
//!
//! Spawns the sibling ephemeral `tomoyo-capture` binary strictly on demand (0 idle RAM).

mod merge_rpc;

use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use tomoyo_sdk::{
    ActionKind, ActionSpec, ExecuteRequest, ExecuteResponse, IconSpec, PluginCallRequest,
    PluginEventKind, PluginEventPayload, PluginMeta, PreviewSpec, QueryContext, ResultCategory,
    ResultItem, TomoyoPlugin,
};

const PLUGIN_ID: &str = "dev.tomoyo.capture";

struct CaptureCmd {
    id: &'static str,
    mode: &'static str,
    title: &'static str,
    subtitle: &'static str,
    badge: &'static str,
    keywords: &'static str,
    base_score: i64,
}

const COMMANDS: &[CaptureCmd] = &[
    CaptureCmd { id: "capture:region", mode: "region", title: "区域截图与标注 (Screenshot & Annotate)", subtitle: "多屏 DPI 精准选区 · 窗口吸附 · 取色放大镜 (C) · 框/箭/画笔/马赛克/贴图", badge: "CAP", keywords: "截图 截屏 区域截图 标注 取色 screenshot capture snap cap shot jt", base_score: 9_850 },
    CaptureCmd { id: "capture:pin_clip", mode: "pin_clipboard", title: "将最近复制内容贴图置顶 (Pin Latest Clipboard)", subtitle: "支持图片、文件、色值与文本卡片 · 滚轮缩放 · Ctrl+滚轮调透明度 · Ctrl+C 复制原文", badge: "PIN", keywords: "贴图 置顶贴图 悬浮图片 文本贴图 色值贴图 pin tie tu clipboard f3", base_score: 9_760 },
    CaptureCmd { id: "capture:ocr", mode: "ocr", title: "截图识字 OCR (Capture & Extract Text)", subtitle: "框选屏幕任意区域后直接调用离线 OCR 并打开对照审校窗", badge: "OCR", keywords: "截图识字 截屏识别 提取文字 截图ocr jtocr capture ocr", base_score: 9_720 },
    CaptureCmd { id: "capture:translate", mode: "translate", title: "截图翻译 (Capture & Translate)", subtitle: "框选外文区域 → 离线 OCR 识字 → 自动打开多引擎双语对照翻译窗", badge: "TR", keywords: "截图翻译 截屏翻译 屏幕翻译 jtfy capture translate", base_score: 9_700 },
    CaptureCmd { id: "capture:record", mode: "record", title: "屏幕录制 MP4 / GIF (Record Screen)", subtitle: "智能预选窗口/区域 → 实时暂停继续 · 支持系统音/麦克风与高清调色板 GIF", badge: "REC", keywords: "录屏 屏幕录制 区域录屏 录制视频 动图 gif mp4 video record rec luping lp", base_score: 9_740 },
    CaptureCmd { id: "capture:scroll", mode: "scroll", title: "滚动长截图 (Scroll Capture)", subtitle: "选区或吸附窗口后直接进入纵/横向长截图 · 支持自动滚动、Ctrl+Z 撤销与 Esc 取消", badge: "LONG", keywords: "长截图 滚动截图 纵横长图 scroll long capture cjt", base_score: 9_750 },
    CaptureCmd { id: "capture:repeat", mode: "repeat_region", title: "重截上次选区并复制 (Repeat Last Region)", subtitle: "一键无弹窗复用上次截图坐标直接截取并复制（首次使用时自动回退选区）", badge: "RPT", keywords: "重截 重复截图 上次区域 repeat last region again", base_score: 9_680 },
    CaptureCmd { id: "capture:toggle_pins", mode: "toggle_pins", title: "一键隐藏 / 恢复全部桌面贴图 (Boss Key)", subtitle: "跨进程广播隐藏或恢复所有置顶贴图窗口（可在插件热键绑定老板键）", badge: "HIDE", keywords: "隐藏贴图 恢复贴图 老板键 boss key hide show toggle pins", base_score: 9_660 },
    CaptureCmd { id: "capture:reopen_last_pin", mode: "reopen_last_pin", title: "恢复最近关闭的贴图 (Reopen Closed Pin)", subtitle: "一键恢复刚误关的桌面贴图（保留最近 3 张，零常驻内存）", badge: "UNDO", keywords: "恢复贴图 撤销关闭 贴图恢复 reopen unpin huifu closed pin", base_score: 9_650 },
    CaptureCmd { id: "capture:merge", mode: "merge", title: "合并图片 / 拼图工作台 (Stitch & Collage)", subtitle: "多图竖拼长图、横向拼接与网格拼图 · 拖拽排序调间距 · 亦可粘贴图片进 Tomoyo 秒拼", badge: "拼图", keywords: "合并图片 拼图 拼长图 长图拼接 宫格拼图 merge stitch collage pt hb pintu", base_score: 9_780 },
];

struct CapturePlugin;

impl TomoyoPlugin for CapturePlugin {
    fn meta(&self) -> PluginMeta {
        PluginMeta::new("原生截图、贴图与录屏", env!("CARGO_PKG_VERSION"))
    }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let kw = ctx.keyword.as_deref().unwrap_or("").to_ascii_lowercase();
        let arg = ctx.args.trim().to_lowercase();
        let attached_imgs = merge_rpc::attached_image_paths(ctx.attached.as_ref());
        let mut out = Vec::new();
        for cmd in COMMANDS {
            let score = match (kw.as_str(), cmd.mode) {
                ("pin", "pin_clipboard") => Some(cmd.base_score + 400),
                ("jtocr", "ocr") => Some(cmd.base_score + 400),
                ("jtfy", "translate") => Some(cmd.base_score + 400),
                ("rec" | "lp", "record") => Some(cmd.base_score + 400),
                ("scroll" | "cjt", "scroll") => Some(cmd.base_score + 400),
                ("merge" | "pt" | "hb" | "pintu", "merge") => Some(cmd.base_score + 450),
                ("cap" | "shot" | "jt" | "", _) => {
                    if arg.is_empty() {
                        Some(cmd.base_score)
                    } else if cmd.keywords.to_lowercase().contains(&arg) || cmd.title.to_lowercase().contains(&arg) {
                        Some(cmd.base_score + 180)
                    } else {
                        None
                    }
                }
                _ => None,
            };
            let Some(final_score) = score else { continue };
            let (action_id, payload) = if cmd.mode == "merge" {
                ("open_merge_studio".to_string(), json!({ "paths": attached_imgs, "layout": "vertical" }))
            } else {
                (format!("run_{}", cmd.mode), json!({ "mode": cmd.mode, "from_launcher": true }))
            };
            let mut actions = vec![ActionSpec {
                id: action_id.clone(), label: cmd.title.into(), shortcut: Some("Enter".into()),
                kind: ActionKind::PluginExecute { plugin_id: PLUGIN_ID.into(), action_id, payload },
            }];
            if cmd.mode == "merge" {
                let p_val = json!({ "paths": attached_imgs, "layout": "vertical", "gap": 8, "padding": 12, "copy": true, "save": true, "reveal": true });
                let lbl = if attached_imgs.len() >= 2 { "直接竖向拼长图并复制保存" } else { "一键竖向合并最近 2 张剪贴板截图" };
                let aid = if attached_imgs.len() >= 2 { "merge_vertical" } else { "merge_recent_clipboard" };
                actions.push(ActionSpec {
                    id: aid.into(), label: lbl.into(), shortcut: None,
                    kind: ActionKind::PluginExecute { plugin_id: PLUGIN_ID.into(), action_id: aid.into(), payload: p_val },
                });
            }
            out.push(ResultItem {
                id: cmd.id.into(), provider_id: PLUGIN_ID.into(), title: cmd.title.into(),
                subtitle: cmd.subtitle.into(), category: ResultCategory::System, score: final_score,
                icon: IconSpec::Monogram(cmd.badge.into()), badge: Some(cmd.badge.into()),
                copy_text: None, actions,
                preview: Some(PreviewSpec::KeyValue {
                    title: cmd.title.into(),
                    entries: vec![
                        ("标注快捷键".into(), "R/E/A/B/H/M/N/X 标注 · C 取色 · V 录屏 · P 贴图 · O 识字 · T 翻译 · Ctrl+S 保存".into()),
                        ("内存原则".into(), "独立按需子进程，用完即退出（0 MB 常驻）".into()),
                    ],
                }),
            });
        }
        out.sort_by_key(|a| std::cmp::Reverse(a.score));
        out
    }

    fn execute(&self, req: &ExecuteRequest) -> ExecuteResponse {
        if let Some(resp) = merge_rpc::handle_merge_execute(req) {
            return resp;
        }
        let path_arg = req.payload.get("path").and_then(|v| v.as_str()).map(str::trim).unwrap_or("");
        let text_arg = req.payload.get("text").and_then(|v| v.as_str()).map(str::trim).unwrap_or("");

        if req.action_id == "pin_image" || (req.action_id == "pin" && !path_arg.is_empty()) {
            if path_arg.is_empty() || !Path::new(path_arg).is_file() {
                return ExecuteResponse { toast: Some("图片文件不存在".into()), ..Default::default() };
            }
            return match spawn_capture_args(&["--pin", path_arg], false) {
                Ok(()) => ExecuteResponse { hide_window: true, ..Default::default() },
                Err(e) => ExecuteResponse { toast: Some(format!("贴图启动失败: {e}")), ..Default::default() },
            };
        }

        if req.action_id == "pin_text" || (req.action_id == "pin" && !text_arg.is_empty()) {
            if text_arg.is_empty() {
                return ExecuteResponse { toast: Some("无有效色值或文本可贴图".into()), ..Default::default() };
            }
            return match spawn_capture_args(&["--pin-text", text_arg], false) {
                Ok(()) => ExecuteResponse { hide_window: true, ..Default::default() },
                Err(e) => ExecuteResponse { toast: Some(format!("贴图启动失败: {e}")), ..Default::default() },
            };
        }

        let mode = resolve_capture_mode(req);
        let delay = req
            .payload
            .get("from_launcher")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        launch_capture_mode(mode, delay)
    }

    fn on_event(&self, ev: &PluginEventPayload) -> ExecuteResponse {
        if ev.event == PluginEventKind::HotkeyTriggered {
            let mode = ev.data.get("hotkey_id").and_then(|v| v.as_str()).unwrap_or("region");
            return launch_capture_mode(mode, false);
        }
        ExecuteResponse::default()
    }

    fn call(&self, req: &PluginCallRequest) -> Result<serde_json::Value, String> {
        merge_rpc::handle_merge_call(req)
    }
}

fn resolve_capture_mode(req: &ExecuteRequest) -> &str {
    if let Some(m) = req.payload.get("mode").and_then(|v| v.as_str()) {
        return m;
    }
    if let Some(stripped) = req.action_id.strip_prefix("run_") {
        return stripped;
    }
    match req.action_id.as_str() {
        "pin" | "pin_clipboard" | "ocr" | "translate" | "record" | "scroll" | "region" | "repeat_region" | "toggle_pins" => {
            req.action_id.as_str()
        }
        _ => "region",
    }
}

fn launch_capture_mode(mode: &str, delay_for_launcher_hide: bool) -> ExecuteResponse {
    if mode == "reopen_last_pin" {
        let dir = merge_rpc::tomoyo_data_dir().join("cache").join("closed_pins");
        let has_any = std::fs::read_dir(dir)
            .ok()
            .is_some_and(|rd| rd.flatten().any(|e| e.path().extension().and_then(|s| s.to_str()) == Some("json")));
        if !has_any {
            return ExecuteResponse {
                toast: Some("暂无最近关闭的贴图".into()),
                ..Default::default()
            };
        }
    }
    let flag = match mode {
        "ocr" => "--ocr",
        "translate" => "--translate",
        "record" => "--record",
        "scroll" => "--scroll",
        "pin_clipboard" | "pin" => "--pin-clipboard",
        "repeat_region" => "--repeat-region",
        "toggle_pins" => "--toggle-pins",
        "reopen_last_pin" => "--reopen-last-pin",
        _ => "--capture",
    };
    match spawn_capture_args(&[flag], delay_for_launcher_hide) {
        Ok(()) => ExecuteResponse { hide_window: true, ..Default::default() },
        Err(e) => ExecuteResponse {
            toast: Some(format!("截图工具启动失败: {e}")),
            ..Default::default()
        },
    }
}

fn locate_capture_bin() -> Result<PathBuf, String> {
    let bin_name = if cfg!(windows) { "tomoyo-capture.exe" } else { "tomoyo-capture" };
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sib = dir.join(bin_name);
        if sib.is_file() {
            return Ok(sib);
        }
        if let Some(p) = dir.parent() {
            let up = p.join(bin_name);
            if up.is_file() {
                return Ok(up);
            }
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for d in std::env::split_paths(&path_var) {
            let cand = d.join(bin_name);
            if cand.is_file() {
                return Ok(cand);
            }
        }
    }
    Err(format!("未找到 {bin_name}"))
}

/// Spawns `tomoyo-capture` detached from the plugin's Job Object / process group so long
/// annotation sessions, screen recordings, and pinned desktop cards are NEVER terminated when
/// `tomoyo-plugin-capture` idles out and exits cleanly after 60s.
fn spawn_detached(exe: &Path, args: &[String]) -> std::io::Result<std::process::Child> {
    let build_cmd = || {
        let mut cmd = Command::new(exe);
        cmd.args(args);
        cmd
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = build_cmd();
        cmd.creation_flags(0x0100_0000 | 0x0000_0200);
        cmd.spawn().or_else(|_| build_cmd().spawn())
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        let mut cmd = build_cmd();
        unsafe {
            cmd.pre_exec(|| { unsafe extern "C" { fn setsid() -> i32; } let _ = setsid(); Ok(()) });
        }
        cmd.spawn()
    }
    #[cfg(all(not(windows), not(target_os = "linux")))]
    {
        build_cmd().spawn()
    }
}

fn spawn_capture_args(args: &[&str], delay_ms_75: bool) -> Result<(), String> {
    let exe = locate_capture_bin()?;
    let owned_args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    if delay_ms_75 {
        let _ = std::thread::Builder::new().name("tomoyo-cap-delay".into()).spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(75));
            let _ = spawn_detached(&exe, &owned_args);
        });
        return Ok(());
    }
    let _child = spawn_detached(&exe, &owned_args).map_err(|e| format!("failed to spawn {}: {e}", exe.display()))?;
    Ok(())
}

fn main() {
    if std::env::args().any(|a| a == "--self-test") {
        let p = CapturePlugin;
        let mut ctx = QueryContext::new("cap", 1, 10);
        ctx.keyword = Some("cap".into());
        ctx.args.clear();
        assert_eq!(p.query(&ctx).len(), 10);
        println!("[OK] tomoyo-plugin-capture v{} self-test passed", env!("CARGO_PKG_VERSION"));
        return;
    }
    tomoyo_sdk::run(CapturePlugin);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_capture_keywords_cleanly() {
        let mut ctx = QueryContext::new("rec", 1, 10);
        ctx.keyword = Some("rec".into());
        ctx.args.clear();
        let hits = CapturePlugin.query(&ctx);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "capture:record");
        let mut sctx = QueryContext::new("scroll", 1, 10);
        sctx.keyword = Some("scroll".into());
        sctx.args.clear();
        assert_eq!(CapturePlugin.query(&sctx)[0].id, "capture:scroll");
        assert_eq!(resolve_capture_mode(&ExecuteRequest::new("pin", "id", json!({}))), "pin");
        assert_eq!(resolve_capture_mode(&ExecuteRequest::new("run_pin_clipboard", "id", json!({}))), "pin_clipboard");
        assert_eq!(resolve_capture_mode(&ExecuteRequest::new("scroll", "id", json!({}))), "scroll");
        assert_eq!(resolve_capture_mode(&ExecuteRequest::new("region", "id", json!({}))), "region");
    }
}
