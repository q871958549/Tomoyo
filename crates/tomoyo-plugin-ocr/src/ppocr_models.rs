//! On-demand model/runtime downloader, SHA-256 verifier, and `.whl` ZIP library extractor
//! for optional offline PP-OCRv4 ONNX inference (~15-22 MB stored outside the main Tomoyo bundle).

use crate::ocr_engine::tomoyo_data_dir;
use flate2::read::DeflateDecoder;
use sha2::{Digest, Sha256};
#[cfg(windows)]
use std::ffi::c_void;
use std::io::Read;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};

#[cfg(windows)]
const ORT_WHL_SHA: &str = "19c2d843eb074f385e8bbb753a40df780511061a63f9def1b216bf53860223fb";
#[cfg(all(not(windows), target_arch = "x86_64"))]
const ORT_WHL_SHA: &str = "bb71a814f66517a65628c9e4a2bb530a6edd2cd5d87ffa0af0f6f773a027d99e";
#[cfg(all(not(windows), target_arch = "aarch64"))]
const ORT_WHL_SHA: &str = "f1f56e898815963d6dc4ee1c35fc6c36506466eff6d16f3cb9848cea4e8c8172";

const DET_MOBILE_SHA: &str = "d2a7720d45a54257208b1e13e36a8479894cb74155a5efe29462512d42f49da9";
const REC_MOBILE_SHA: &str = "48fc40f24f6d2a207a2b1091d3437eb3cc3eb6b676dc3ef9c37384005483683b";

#[cfg(windows)]
const ORT_URLS: &[(&str, Option<&str>)] = &[
    ("https://pypi.tuna.tsinghua.edu.cn/packages/dd/80/76979e0b744307d488c79e41051117634b956612cc731f1028eb17ee7294/onnxruntime-1.20.1-cp312-cp312-win_amd64.whl", Some(ORT_WHL_SHA)),
    ("https://files.pythonhosted.org/packages/dd/80/76979e0b744307d488c79e41051117634b956612cc731f1028eb17ee7294/onnxruntime-1.20.1-cp312-cp312-win_amd64.whl", Some(ORT_WHL_SHA)),
];
#[cfg(all(not(windows), target_arch = "x86_64"))]
const ORT_URLS: &[(&str, Option<&str>)] = &[
    ("https://pypi.tuna.tsinghua.edu.cn/packages/47/42/2f71f5680834688a9c81becbe5c5bb996fd33eaed5c66ae0606c3b1d6a02/onnxruntime-1.20.1-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl", Some(ORT_WHL_SHA)),
    ("https://files.pythonhosted.org/packages/47/42/2f71f5680834688a9c81becbe5c5bb996fd33eaed5c66ae0606c3b1d6a02/onnxruntime-1.20.1-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl", Some(ORT_WHL_SHA)),
];
#[cfg(all(not(windows), target_arch = "aarch64"))]
const ORT_URLS: &[(&str, Option<&str>)] = &[
    ("https://pypi.tuna.tsinghua.edu.cn/packages/c5/9d/a42a84e10f1744dd27c6f2f9280cc3fb98f869dd19b7cd042e391ee2ab61/onnxruntime-1.20.1-cp312-cp312-manylinux_2_27_aarch64.manylinux_2_28_aarch64.whl", Some(ORT_WHL_SHA)),
    ("https://files.pythonhosted.org/packages/c5/9d/a42a84e10f1744dd27c6f2f9280cc3fb98f869dd19b7cd042e391ee2ab61/onnxruntime-1.20.1-cp312-cp312-manylinux_2_27_aarch64.manylinux_2_28_aarch64.whl", Some(ORT_WHL_SHA)),
];
#[cfg(all(not(windows), not(any(target_arch = "x86_64", target_arch = "aarch64"))))]
const ORT_URLS: &[(&str, Option<&str>)] = &[];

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
    #[cfg(windows)]
    let ort_dll = dir.join("onnxruntime.dll");
    #[cfg(not(windows))]
    let ort_dll = [
        "/usr/lib/libonnxruntime.so",
        "/usr/lib64/libonnxruntime.so",
        "/usr/lib/x86_64-linux-gnu/libonnxruntime.so",
        "/usr/lib/aarch64-linux-gnu/libonnxruntime.so",
        "/usr/local/lib/libonnxruntime.so",
    ]
    .iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
    .unwrap_or_else(|| dir.join("libonnxruntime.so"));

    ModelPaths {
        ort_dll,
        det_onnx: dir.join("ch_PP-OCRv4_det_mobile.onnx"),
        rec_onnx: dir.join("ch_PP-OCRv4_rec_mobile.onnx"),
        dict_txt: dir.join("ppocr_keys_v1.txt"),
        dir,
    }
}

pub fn ppocr_status() -> PpocrStatus {
    let p = model_paths();
    let rt_name = if cfg!(windows) { "onnxruntime.dll" } else { "libonnxruntime.so" };
    let checks = [
        (rt_name, &p.ort_dll, 500_000u64),
        ("ch_PP-OCRv4_det_mobile.onnx", &p.det_onnx, 1_000_000),
        ("ch_PP-OCRv4_rec_mobile.onnx", &p.rec_onnx, 2_000_000),
        ("ppocr_keys_v1.txt", &p.dict_txt, 10_000),
    ];
    let mut missing = Vec::new();
    let mut total_bytes = 0u64;
    for (name, path, min_sz) in checks {
        if let Ok(m) = std::fs::metadata(path) && m.is_file() && m.len() >= min_sz { total_bytes += m.len(); }
        else { missing.push(name); }
    }
    PpocrStatus { installed: missing.is_empty(), dir: p.dir, total_bytes, missing }
}

pub fn install_ppocr_models() -> Result<PpocrStatus, String> {
    let p = model_paths();
    std::fs::create_dir_all(&p.dir).map_err(|e| format!("创建模型目录失败: {e}"))?;

    if !p.ort_dll.is_file() || p.ort_dll.metadata().map(|m| m.len()).unwrap_or(0) < 500_000 {
        if ORT_URLS.is_empty() {
            return Err("当前架构暂未提供内置 ONNX Runtime 下载源，请通过系统包管理器安装 onnxruntime".into());
        }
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
                if let Some(exp) = expected_sha && !sha256_hex(&bytes).eq_ignore_ascii_case(exp) {
                    errs.push(format!("{url}: SHA-256 不匹配"));
                    continue;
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

#[cfg(not(windows))]
fn http_get_bytes(url: &str) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") { return Err("仅支持 HTTPS 下载".into()); }
    let out = std::process::Command::new("curl")
        .args(["-fsSL", "--connect-timeout", "15", "--max-time", "60", "--max-filesize", "67108864", "-A", "Tomoyo-OCR/2.0", url])
        .output()
        .map_err(|e| format!("调用 curl 失败: {e}"))?;
    if !out.status.success() { return Err(format!("curl 下载失败: {}", String::from_utf8_lossy(&out.stderr).trim())); }
    if out.stdout.len() > 64 * 1024 * 1024 { return Err("响应超过 64 MB 安全上限".into()); }
    Ok(out.stdout)
}

#[cfg(windows)]
fn to_w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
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

fn ort_lib_dest(base: &str) -> Option<&str> {
    #[cfg(windows)]
    { matches!(base, "onnxruntime.dll" | "onnxruntime_providers_shared.dll").then_some(base) }
    #[cfg(not(windows))]
    if base == "libonnxruntime.so" || base.starts_with("libonnxruntime.so.") { Some("libonnxruntime.so") }
    else if base == "libonnxruntime_providers_shared.so" { Some("libonnxruntime_providers_shared.so") }
    else { None }
}

/// Extracts ONNX Runtime shared libraries from an official `.whl` archive via ZIP Central Directory.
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
        let Some(dest_name) = ort_lib_dest(base) else { continue; };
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
        let target = out_dir.join(dest_name);
        let tmp = target.with_extension("tmp");
        std::fs::write(&tmp, decoded).map_err(|e| format!("写出运行库失败: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
        }
        let _ = std::fs::remove_file(&target);
        std::fs::rename(&tmp, target).map_err(|e| format!("替换运行库失败: {e}"))?;
        if matches!(dest_name, "onnxruntime.dll" | "libonnxruntime.so") { found_main = true; }
    }
    if found_main { Ok(()) } else { Err("whl 包内未找到 ONNX Runtime 主库".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_main_ort_library_from_stored_wheel_zip() {
        let entry = if cfg!(windows) { b"onnxruntime/capi/onnxruntime.dll".as_slice() } else { b"onnxruntime/capi/libonnxruntime.so.1.20.1".as_slice() };
        let pay = b"ELF-TEST-ORT";
        let (nl, pl) = (entry.len() as u16, pay.len() as u32);
        let mut zip = Vec::new();
        zip.extend_from_slice(b"PK\x03\x04");
        for v in [20u16, 0, 0, 0, 0, 0, 0] { zip.extend_from_slice(&v.to_le_bytes()); }
        for v in [pl, pl] { zip.extend_from_slice(&v.to_le_bytes()); }
        for v in [nl, 0u16] { zip.extend_from_slice(&v.to_le_bytes()); }
        zip.extend_from_slice(entry);
        zip.extend_from_slice(pay);
        let cd_off = zip.len() as u32;
        zip.extend_from_slice(b"PK\x01\x02");
        zip.extend_from_slice(&[0u8; 16]);
        for v in [pl, pl] { zip.extend_from_slice(&v.to_le_bytes()); }
        zip.extend_from_slice(&nl.to_le_bytes());
        zip.extend_from_slice(&[0u8; 16]);
        zip.extend_from_slice(entry);
        let cd_len = (zip.len() as u32) - cd_off;
        zip.extend_from_slice(b"PK\x05\x06");
        zip.extend_from_slice(&[0u8; 4]);
        for v in [1u16, 1u16] { zip.extend_from_slice(&v.to_le_bytes()); }
        zip.extend_from_slice(&cd_len.to_le_bytes());
        zip.extend_from_slice(&cd_off.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());

        let out = std::env::temp_dir().join(format!("tomoyo_ort_whl_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        extract_ort_dlls_from_whl(&zip, &out).unwrap();
        let expected = out.join(if cfg!(windows) { "onnxruntime.dll" } else { "libonnxruntime.so" });
        assert_eq!(std::fs::read(expected).unwrap(), pay);
        let _ = std::fs::remove_dir_all(&out);
    }
}
