//! On-demand WinHTTP model/runtime downloader, SHA-256 verifier, and `.whl` ZIP DLL extractor
//! for optional offline PP-OCRv4 ONNX inference (~15-18 MB stored outside the main Tomoyo bundle).

use crate::ocr_engine::tomoyo_data_dir;
use flate2::read::DeflateDecoder;
use sha2::{Digest, Sha256};
use std::ffi::c_void;
use std::io::Read;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};

const ORT_WHL_SHA: &str = "19c2d843eb074f385e8bbb753a40df780511061a63f9def1b216bf53860223fb";
const DET_MOBILE_SHA: &str = "d2a7720d45a54257208b1e13e36a8479894cb74155a5efe29462512d42f49da9";
const REC_MOBILE_SHA: &str = "48fc40f24f6d2a207a2b1091d3437eb3cc3eb6b676dc3ef9c37384005483683b";

const ORT_URLS: &[(&str, Option<&str>)] = &[
    ("https://pypi.tuna.tsinghua.edu.cn/packages/dd/80/76979e0b744307d488c79e41051117634b956612cc731f1028eb17ee7294/onnxruntime-1.20.1-cp312-cp312-win_amd64.whl", Some(ORT_WHL_SHA)),
    ("https://files.pythonhosted.org/packages/dd/80/76979e0b744307d488c79e41051117634b956612cc731f1028eb17ee7294/onnxruntime-1.20.1-cp312-cp312-win_amd64.whl", Some(ORT_WHL_SHA)),
];
const DET_URLS: &[(&str, Option<&str>)] = &[
    ("https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv4/det/ch_PP-OCRv4_det_mobile.onnx", Some(DET_MOBILE_SHA)),
    ("https://hf-mirror.com/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_det_infer.onnx", None),
    ("https://huggingface.co/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_det_infer.onnx", None),
];
const REC_URLS: &[(&str, Option<&str>)] = &[
    ("https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv4/rec/ch_PP-OCRv4_rec_mobile.onnx", Some(REC_MOBILE_SHA)),
    ("https://hf-mirror.com/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_rec_infer.onnx", None),
    ("https://huggingface.co/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_rec_infer.onnx", None),
];
const DICT_URLS: &[(&str, Option<&str>)] = &[
    ("https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/paddle/PP-OCRv4/rec/ch_PP-OCRv4_rec_mobile/ppocr_keys_v1.txt", None),
    ("https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/main/ppocr/utils/ppocr_keys_v1.txt", None),
];

pub struct ModelPaths {
    pub dir: PathBuf,
    pub ort_dll: PathBuf,
    pub det_onnx: PathBuf,
    pub rec_onnx: PathBuf,
    pub dict_txt: PathBuf,
}

#[derive(Debug, Clone)]
pub struct PpocrStatus {
    pub installed: bool,
    pub dir: PathBuf,
    pub total_bytes: u64,
    pub missing: Vec<&'static str>,
}

pub fn model_paths() -> ModelPaths {
    let dir = tomoyo_data_dir().join("models").join("ocr");
    ModelPaths {
        ort_dll: dir.join("onnxruntime.dll"),
        det_onnx: dir.join("ch_PP-OCRv4_det_mobile.onnx"),
        rec_onnx: dir.join("ch_PP-OCRv4_rec_mobile.onnx"),
        dict_txt: dir.join("ppocr_keys_v1.txt"),
        dir,
    }
}

pub fn ppocr_status() -> PpocrStatus {
    let p = model_paths();
    let checks = [
        ("onnxruntime.dll", &p.ort_dll, 500_000u64),
        ("ch_PP-OCRv4_det_mobile.onnx", &p.det_onnx, 1_000_000),
        ("ch_PP-OCRv4_rec_mobile.onnx", &p.rec_onnx, 2_000_000),
        ("ppocr_keys_v1.txt", &p.dict_txt, 10_000),
    ];
    let mut missing = Vec::new();
    let mut total_bytes = 0u64;
    for (name, path, min_sz) in checks {
        if let Ok(meta) = std::fs::metadata(path)
            && meta.is_file()
            && meta.len() >= min_sz
        {
            total_bytes += meta.len();
        } else {
            missing.push(name);
        }
    }
    PpocrStatus { installed: missing.is_empty(), dir: p.dir, total_bytes, missing }
}

pub fn install_ppocr_models() -> Result<PpocrStatus, String> {
    let p = model_paths();
    std::fs::create_dir_all(&p.dir).map_err(|e| format!("创建模型目录失败: {e}"))?;

    if !p.ort_dll.is_file() || p.ort_dll.metadata().map(|m| m.len()).unwrap_or(0) < 500_000 {
        let whl = fetch_mirrors(ORT_URLS, 1_000_000)?;
        extract_ort_dlls_from_whl(&whl, &p.dir)?;
    }
    ensure_file(&p.det_onnx, DET_URLS, 1_000_000)?;
    ensure_file(&p.rec_onnx, REC_URLS, 2_000_000)?;
    ensure_file(&p.dict_txt, DICT_URLS, 10_000)?;
    let st = ppocr_status();
    if st.installed { Ok(st) } else { Err(format!("模型校验缺失: {:?}", st.missing)) }
}

fn ensure_file(dest: &Path, mirrors: &[(&str, Option<&str>)], min_bytes: usize) -> Result<(), String> {
    if let Ok(m) = std::fs::metadata(dest) && m.is_file() && m.len() >= min_bytes as u64 {
        return Ok(());
    }
    let bytes = fetch_mirrors(mirrors, min_bytes)?;
    let tmp = dest.with_extension("tmp");
    std::fs::write(&tmp, &bytes).map_err(|e| format!("写入文件失败: {e}"))?;
    let _ = std::fs::remove_file(dest);
    std::fs::rename(&tmp, dest).map_err(|e| format!("重命名文件失败: {e}"))
}

fn fetch_mirrors(mirrors: &[(&str, Option<&str>)], min_bytes: usize) -> Result<Vec<u8>, String> {
    let mut errs = Vec::new();
    for &(url, expected_sha) in mirrors {
        match http_get_bytes(url) {
            Ok(bytes) => {
                if bytes.len() < min_bytes {
                    errs.push(format!("{url}: 体积异常 {} B", bytes.len()));
                    continue;
                }
                if let Some(exp) = expected_sha {
                    let got = sha256_hex(&bytes);
                    if !got.eq_ignore_ascii_case(exp) {
                        errs.push(format!("{url}: SHA-256 不匹配"));
                        continue;
                    }
                }
                return Ok(bytes);
            }
            Err(e) => errs.push(format!("{url}: {e}")),
        }
    }
    Err(format!("全部镜像下载失败：{}", errs.join(" | ")))
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn to_w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn http_get_bytes(url: &str) -> Result<Vec<u8>, String> {
    let rest = url.strip_prefix("https://").ok_or("仅支持 HTTPS 下载")?;
    let (host_port, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (host, port) = host_port
        .rsplit_once(':')
        .and_then(|(h, p)| p.parse::<u16>().ok().map(|pn| (h, pn)))
        .unwrap_or((host_port, 443));
    let full_path = format!("/{path}");
    let (ua, whost, wpath) = (to_w("Tomoyo-OCR/2.0"), to_w(host), to_w(&full_path));

    let sess = unsafe { WinHttpOpen(PCWSTR(ua.as_ptr()), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0) };
    if sess.is_null() { return Err("WinHttpOpen 失败".into()); }
    let conn = unsafe { WinHttpConnect(sess, PCWSTR(whost.as_ptr()), port, 0) };
    if conn.is_null() {
        unsafe { let _ = WinHttpCloseHandle(sess); }
        return Err("WinHttpConnect 失败".into());
    }
    let req = unsafe { WinHttpOpenRequest(conn, PCWSTR(to_w("GET").as_ptr()), PCWSTR(wpath.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE) };
    if req.is_null() {
        unsafe { let _ = WinHttpCloseHandle(conn); let _ = WinHttpCloseHandle(sess); }
        return Err("WinHttpOpenRequest 失败".into());
    }

    let policy = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
    unsafe {
        let _ = WinHttpSetTimeouts(req, 15_000, 15_000, 30_000, 60_000);
        let _ = WinHttpSetOption(Some(req), WINHTTP_OPTION_REDIRECT_POLICY, Some(&policy.to_ne_bytes()));
    }
    let ok = unsafe { WinHttpSendRequest(req, None, None, 0, 0, 0) }.is_ok()
        && unsafe { WinHttpReceiveResponse(req, std::ptr::null_mut()) }.is_ok();
    let mut out = Vec::new();
    let res = if ok {
        let (mut code, mut clen) = (0u32, 4u32);
        let _ = unsafe { WinHttpQueryHeaders(req, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some((&mut code as *mut u32).cast()), &mut clen, std::ptr::null_mut()) };
        if code >= 400 {
            Err(format!("HTTP {code}"))
        } else {
            let mut avail = 0u32;
            while unsafe { WinHttpQueryDataAvailable(req, &mut avail) }.is_ok() && avail > 0 {
                let mut buf = vec![0u8; avail as usize];
                let mut read = 0u32;
                unsafe { WinHttpReadData(req, buf.as_mut_ptr() as *mut c_void, avail, &mut read) }
                    .map_err(|e| format!("读取响应失败: {e}"))?;
                out.extend_from_slice(&buf[..read as usize]);
                if out.len() > 64 * 1024 * 1024 {
                    unsafe { let _ = WinHttpCloseHandle(req); let _ = WinHttpCloseHandle(conn); let _ = WinHttpCloseHandle(sess); }
                    return Err("响应超过 64 MB 安全上限".into());
                }
            }
            Ok(out)
        }
    } else {
        Err("HTTPS 请求超时或网络错误".into())
    };
    unsafe { let _ = WinHttpCloseHandle(req); let _ = WinHttpCloseHandle(conn); let _ = WinHttpCloseHandle(sess); }
    res
}

fn le16(b: &[u8]) -> u16 { u16::from_le_bytes([b[0], b[1]]) }
fn le32(b: &[u8]) -> u32 { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) }

/// Extracts `onnxruntime.dll` (and `onnxruntime_providers_shared.dll` if present) using Central Directory.
pub fn extract_ort_dlls_from_whl(zip: &[u8], out_dir: &Path) -> Result<(), String> {
    if zip.len() < 22 { return Err("无效的 whl ZIP 文件".into()); }
    let min_off = zip.len().saturating_sub(65_557);
    let eocd = (min_off..=zip.len() - 22)
        .rev()
        .find(|&i| &zip[i..i + 4] == b"PK\x05\x06")
        .ok_or("未找到 ZIP EOCD 目录")?;
    let total = le16(&zip[eocd + 10..eocd + 12]) as usize;
    let cd_off = le32(&zip[eocd + 16..eocd + 20]) as usize;
    let mut pos = cd_off;
    let mut found_main = false;

    for _ in 0..total {
        if pos + 46 > zip.len() || &zip[pos..pos + 4] != b"PK\x01\x02" { break; }
        let method = le16(&zip[pos + 10..pos + 12]);
        let comp_sz = le32(&zip[pos + 20..pos + 24]) as usize;
        let name_len = le16(&zip[pos + 28..pos + 30]) as usize;
        let extra_len = le16(&zip[pos + 30..pos + 32]) as usize;
        let cmt_len = le16(&zip[pos + 32..pos + 34]) as usize;
        let lfh_off = le32(&zip[pos + 42..pos + 46]) as usize;
        let name = String::from_utf8_lossy(&zip[pos + 46..pos + 46 + name_len]);
        pos += 46 + name_len + extra_len + cmt_len;

        let base = name.rsplit('/').next().unwrap_or("");
        if !matches!(base, "onnxruntime.dll" | "onnxruntime_providers_shared.dll") {
            continue;
        }
        if lfh_off + 30 > zip.len() || &zip[lfh_off..lfh_off + 4] != b"PK\x03\x04" {
            return Err("无效的 ZIP 本地头".into());
        }
        let lfh_nl = le16(&zip[lfh_off + 26..lfh_off + 28]) as usize;
        let lfh_el = le16(&zip[lfh_off + 28..lfh_off + 30]) as usize;
        let data_start = lfh_off + 30 + lfh_nl + lfh_el;
        let raw = zip.get(data_start..data_start + comp_sz).ok_or("ZIP 数据偏移越界")?;
        let decoded = match method {
            0 => raw.to_vec(),
            8 => {
                let mut dec = Vec::new();
                DeflateDecoder::new(raw).read_to_end(&mut dec).map_err(|e| format!("ZIP Deflate 失败: {e}"))?;
                dec
            }
            m => return Err(format!("不支持的 ZIP 压缩方式 {m}")),
        };
        let target = out_dir.join(base);
        let tmp = target.with_extension("tmp");
        std::fs::write(&tmp, decoded).map_err(|e| format!("写出 DLL 失败: {e}"))?;
        let _ = std::fs::remove_file(&target);
        std::fs::rename(&tmp, target).map_err(|e| format!("替换 DLL 失败: {e}"))?;
        if base == "onnxruntime.dll" { found_main = true; }
    }
    if found_main { Ok(()) } else { Err("whl 包内未找到 onnxruntime.dll".into()) }
}
