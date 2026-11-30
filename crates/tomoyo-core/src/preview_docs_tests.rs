use super::*;

fn make_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut cd = Vec::new();
    for &(name, data) in entries {
        let off = buf.len() as u32;
        let nb = name.as_bytes();
        buf.extend_from_slice(b"PK\x03\x04\x14\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00");
        buf.extend_from_slice(&(data.len() as u32).to_le_bytes());
        buf.extend_from_slice(&(data.len() as u32).to_le_bytes());
        buf.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(nb);
        buf.extend_from_slice(data);

        cd.extend_from_slice(b"PK\x01\x02\x14\x00\x14\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00");
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&off.to_le_bytes());
        cd.extend_from_slice(nb);
    }
    let cd_off = buf.len() as u32;
    buf.extend_from_slice(&cd);
    buf.extend_from_slice(b"PK\x05\x06\x00\x00\x00\x00");
    buf.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    buf.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    buf.extend_from_slice(&(cd.len() as u32).to_le_bytes());
    buf.extend_from_slice(&cd_off.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf
}

#[test]
fn previews_zip_docx_and_pdf_bounded() {
    let dir = std::env::temp_dir().join(format!("tomoyo_docprev_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);

    let zip_p = dir.join("demo.zip");
    std::fs::write(&zip_p, make_stored_zip(&[("src/main.rs", b"fn main() {}")])).unwrap();
    let zp = try_preview_document(&zip_p, "zip", "demo.zip", 100, "100 B", "2026-11-21").unwrap();
    assert!(zp.body.contains("src/main.rs"));

    let docx_p = dir.join("spec.docx");
    let xml = b"<w:document><w:body><w:p><w:r><w:t>Tomoyo &amp; Rust</w:t></w:r></w:p></w:body></w:document>";
    std::fs::write(&docx_p, make_stored_zip(&[("word/document.xml", xml)])).unwrap();
    let dp = try_preview_document(&docx_p, "docx", "spec.docx", 200, "200 B", "2026-11-21").unwrap();
    assert!(dp.body.contains("Tomoyo & Rust"));

    let pdf_p = dir.join("guide.pdf");
    std::fs::write(&pdf_p, b"%PDF-1.7\n<< /Type /Pages /Count 12 >>\n<< /Title (Tomoyo Guide) /Author (Dev) >>").unwrap();
    let pp = try_preview_document(&pdf_p, "pdf", "guide.pdf", 90, "90 B", "2026-11-21").unwrap();
    assert!(pp.meta_line.contains("12 页"));
    assert!(pp.body.contains("Tomoyo Guide"));

    let _ = std::fs::remove_dir_all(&dir);
}
