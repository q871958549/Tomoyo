use super::*;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use std::io::Write;

fn build_test_zip(items: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data, deflate) in items {
        let lh_off = out.len() as u32;
        let crc = crc32fast::hash(data);
        let comp = if *deflate {
            let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
            enc.write_all(data).unwrap();
            enc.finish().unwrap()
        } else {
            data.to_vec()
        };
        let method: u16 = if *deflate { 8 } else { 0 };
        let nb = name.as_bytes();
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(&comp);

        cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&method.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&lh_off.to_le_bytes());
        cd.extend_from_slice(nb);
    }
    let cd_off = out.len() as u32;
    let cd_size = cd.len() as u32;
    out.extend_from_slice(&cd);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(items.len() as u16).to_le_bytes());
    out.extend_from_slice(&(items.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[test]
fn unpacks_stored_and_deflated_archives_and_strips_single_root() {
    let manifest = b"id = \"dev.test.zip\"\nname = \"ZipTest\"\nversion = \"0.1.0\"\n";
    let zip = build_test_zip(&[
        ("my-plugin-v1/tomoyo-plugin.toml", manifest, true),
        ("my-plugin-v1/main.py", b"print('ok')\n", false),
    ]);
    let entries = flatten_plugin_root(extract_zip_entries(&zip).unwrap()).unwrap();
    assert_eq!(entries.get(Path::new("tomoyo-plugin.toml")).unwrap(), manifest);
    assert_eq!(entries.get(Path::new("main.py")).unwrap(), b"print('ok')\n");
}

#[test]
fn rejects_zip_slip_traversal() {
    let zip = build_test_zip(&[("../../evil.txt", b"boom", false)]);
    let err = extract_zip_entries(&zip).unwrap_err();
    assert!(err.contains("非法越权路径"));
}

#[test]
fn auto_id_zip_installs_and_checks_sha() {
    let dir = std::env::temp_dir().join(format!("tomoyo_zip_aid_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = b"id = \"dev.test.auto\"\nname = \"Auto\"\nversion = \"0.1.0\"\n[runtime]\nkind = \"webview\"\nentry = \"index.html\"\n[triggers]\nkeywords = [\"a\"]\n";
    let zip_path = dir.join("pkg.zip");
    std::fs::write(&zip_path, build_test_zip(&[("root/tomoyo-plugin.toml", manifest, false), ("root/index.html", b"<html/>", false)])).unwrap();
    assert!(install_zip_auto_id(&zip_path, &"f".repeat(64), &dir).unwrap_err().contains("不匹配"));
    let sha = compute_file_sha256(&zip_path).unwrap();
    let (id, dest, _) = install_zip_auto_id(&zip_path, &sha, &dir).unwrap();
    assert_eq!(id, "dev.test.auto");
    assert!(dest.ends_with("dev-test-auto") && dest.join("tomoyo-plugin.toml").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}
