//! Pass a launch payload privately to one child. A shared "last request" file
//! is not a transport: concurrent captures and long OCR text must stay distinct.
use std::io::{self, Read, Write};
use std::process::{Command, Stdio};

const MAX_QUERY_BYTES: usize = 1024 * 1024;

pub fn launch(cmd: &mut Command, query: &str) -> io::Result<()> {
    if query.len() > MAX_QUERY_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "文本过长，请分段处理"));
    }
    let mut child = cmd.arg("--query-stdin").stdin(Stdio::piped()).spawn()?;
    let result = match child.stdin.take() {
        Some(mut pipe) => pipe.write_all(query.as_bytes()),
        None => Err(io::Error::other("工作台输入管道不可用")),
    };
    // Close stdin before waiting. The caller can be a long-lived OCR window.
    std::thread::Builder::new().name("tomoyo-query".into()).spawn(move || { let _ = child.wait(); })?;
    result
}

pub fn read(reader: impl Read) -> io::Result<String> {
    let mut query = String::new();
    reader.take(MAX_QUERY_BYTES as u64 + 1).read_to_string(&mut query)?;
    if query.is_empty() || query.len() > MAX_QUERY_BYTES {
        Err(io::Error::new(io::ErrorKind::InvalidData, "工作台输入长度无效"))
    } else {
        Ok(query)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_long_multilingual_text_and_fails_closed() {
        let raw = "一行 JSON {\"text\":\"你好\"}\n".repeat(5000);
        assert_eq!(read(raw.as_bytes()).unwrap(), raw);
        assert!(read(&[][..]).is_err());
        assert!(read(&[255][..]).is_err());
        assert!(read(vec![b'a'; MAX_QUERY_BYTES + 1].as_slice()).is_err());
    }
}
