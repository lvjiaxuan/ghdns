//! hosts 文件：ghdns 区块的构建、剥离、原子写入与回读校验，以及刷新 DNS 缓存。
//!
//! 区块格式：
//!
//! ```text
//!
//! # --- ghdns start ---
//! # latency 50ms
//! 20.205.243.166 github.com
//! # --- ghdns end ---
//! ```
//!
//! 写入时同时剥离 dnspick 的旧区块（`# --- dnspick start/end ---`），其余内容按字节原样保留。

use std::fs;
use std::io;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::Command;

use thiserror::Error;

use crate::model::HostsEntry;

pub const START_MARKER: &str = "# --- ghdns start";
pub const END_MARKER: &str = "# --- ghdns end";
pub const LEGACY_START_MARKER: &str = "# --- dnspick start";
pub const LEGACY_END_MARKER: &str = "# --- dnspick end";

#[derive(Debug, Error)]
pub enum HostsError {
    #[error("读取 hosts 文件失败：{0}")]
    Read(#[source] io::Error),
    #[error("写入 hosts 文件失败：{0}")]
    Write(#[source] io::Error),
    #[error("hosts 文件写入后回读内容不一致，可能被安全软件拦截或权限不足")]
    VerifyFailed,
    #[error("没有可写入的条目")]
    NoEntries,
    #[error("刷新 DNS 缓存失败：{0}")]
    Flush(String),
}

/// 默认 hosts 路径：`%SystemRoot%\System32\drivers\etc\hosts`。
pub fn default_hosts_path() -> PathBuf {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    Path::new(&root).join(r"System32\drivers\etc\hosts")
}

/// 把条目渲染成区块文本。开头的空行用于与原有内容隔开。
pub fn render_block(entries: &[HostsEntry], newline: &str) -> String {
    let mut s = String::from(newline);
    s.push_str(START_MARKER);
    s.push_str(" ---");
    s.push_str(newline);
    for e in entries {
        s.push_str(&format!(
            "# latency {}ms{newline}{ip} {domain}{newline}",
            e.latency_ms,
            ip = e.ip,
            domain = e.domain
        ));
    }
    s.push_str(END_MARKER);
    s.push_str(" ---");
    s.push_str(newline);
    s
}

/// 一行：内容（不含换行符及其前的 `\r`）与原始行尾。
struct Line<'a> {
    body: &'a [u8],
    ending: &'a [u8],
}

fn split_lines(content: &[u8]) -> Vec<Line<'_>> {
    let mut out = Vec::new();
    let mut rest = content;
    while !rest.is_empty() {
        match rest.iter().position(|&b| b == b'\n') {
            Some(i) => {
                let body = rest[..i].strip_suffix(b"\r").unwrap_or(&rest[..i]);
                out.push(Line {
                    body,
                    ending: &rest[body.len()..=i],
                });
                rest = &rest[i + 1..];
            }
            None => {
                let body = rest.strip_suffix(b"\r").unwrap_or(rest);
                out.push(Line { body, ending: &[] });
                break;
            }
        }
    }
    out
}

fn starts_with_marker(body: &[u8], marker: &str) -> bool {
    let body = trim_ascii_start(body);
    body.starts_with(marker.as_bytes())
}

fn trim_ascii_start(mut bytes: &[u8]) -> &[u8] {
    while let Some((first, rest)) = bytes.split_first() {
        if first.is_ascii_whitespace() {
            bytes = rest;
        } else {
            break;
        }
    }
    bytes
}

/// 去掉 ghdns 与 dnspick 区块。返回剩余内容，以及是否删掉过区块。
fn strip_blocks(content: &[u8]) -> (Vec<u8>, bool) {
    let mut out: Vec<u8> = Vec::with_capacity(content.len());
    let mut in_block = false;
    let mut changed = false;
    // `out` 中最近一个空行的起始位置，区块开头的空行由我们写入，剥离时一并去掉。
    let mut last_blank: Option<usize> = None;

    for line in split_lines(content) {
        if !in_block
            && (starts_with_marker(line.body, START_MARKER)
                || starts_with_marker(line.body, LEGACY_START_MARKER))
        {
            in_block = true;
            changed = true;
            if let Some(i) = last_blank.take() {
                out.truncate(i);
            }
            continue;
        }
        if in_block {
            if starts_with_marker(line.body, END_MARKER)
                || starts_with_marker(line.body, LEGACY_END_MARKER)
            {
                in_block = false;
            }
            continue;
        }
        last_blank = if line.body.is_empty() {
            Some(out.len())
        } else {
            None
        };
        out.extend_from_slice(line.body);
        out.extend_from_slice(line.ending);
    }

    if !changed {
        return (content.to_vec(), false);
    }
    (out, true)
}

fn detect_newline(content: &[u8]) -> &'static str {
    if content.windows(2).any(|w| w == b"\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// 剥离旧区块后的内容 + 新区块。
fn compose(base: &[u8], block: &str, newline: &str) -> Vec<u8> {
    let mut out = base.to_vec();
    if out.is_empty() {
        // 文件里只有我们的区块，不需要分隔空行
        out.extend_from_slice(block.trim_start_matches(newline).as_bytes());
    } else {
        if !out.ends_with(b"\n") {
            out.extend_from_slice(newline.as_bytes());
        }
        out.extend_from_slice(block.as_bytes());
    }
    out
}

/// 取消目标的只读属性，让 rename 能覆盖。
fn clear_readonly(path: &Path) -> io::Result<()> {
    let mut perms = fs::metadata(path)?.permissions();
    perms.set_readonly(false);
    fs::set_permissions(path, perms)
}

/// 写同目录临时文件再 rename 覆盖，避免中途失败把 hosts 截断。
fn atomic_write(path: &Path, data: &[u8]) -> Result<(), HostsError> {
    let mut tmp = PathBuf::from(path.as_os_str());
    tmp.set_extension("ghdns.tmp");
    if let Err(e) = fs::write(&tmp, data) {
        let _ = fs::remove_file(&tmp);
        return Err(HostsError::Write(e));
    }
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(_) => {
            let retried = clear_readonly(path).and_then(|()| fs::rename(&tmp, path));
            if let Err(e) = retried {
                let _ = fs::remove_file(&tmp);
                return Err(HostsError::Write(e));
            }
            Ok(())
        }
    }
}

fn verify(path: &Path, expected: &[u8]) -> Result<(), HostsError> {
    let actual = fs::read(path).map_err(HostsError::Read)?;
    if actual == expected {
        Ok(())
    } else {
        Err(HostsError::VerifyFailed)
    }
}

/// 把最优 IP 写入 hosts：剥离旧区块 → 追加新区块 → 临时文件替换 → 回读校验。
pub fn write_block(path: &Path, entries: &[HostsEntry]) -> Result<(), HostsError> {
    if entries.is_empty() {
        return Err(HostsError::NoEntries);
    }
    let original = fs::read(path).map_err(HostsError::Read)?;
    let newline = detect_newline(&original);
    let (base, _) = strip_blocks(&original);
    let content = compose(&base, &render_block(entries, newline), newline);
    atomic_write(path, &content)?;
    verify(path, &content)
}

/// 仅剥离 ghdns 与 dnspick 区块，其它内容原样保留。返回文件是否发生变化。
pub fn clear_blocks(path: &Path) -> Result<bool, HostsError> {
    let original = fs::read(path).map_err(HostsError::Read)?;
    let (stripped, changed) = strip_blocks(&original);
    if !changed {
        return Ok(false);
    }
    atomic_write(path, &stripped)?;
    verify(path, &stripped)?;
    Ok(true)
}

/// 读取 hosts 中 ghdns 区块的状态，用于界面预览。
pub fn read_state(path: &Path) -> Result<crate::model::HostsState, HostsError> {
    let raw = fs::read(path).map_err(HostsError::Read)?;
    let text = String::from_utf8_lossy(&raw);
    let mut entries = Vec::new();
    let mut block_lines: Vec<&str> = Vec::new();
    let mut has_legacy_block = false;
    let mut in_block = false;
    let mut pending_latency: Option<u64> = None;

    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with(LEGACY_START_MARKER) {
            has_legacy_block = true;
        }
        if trimmed.starts_with(START_MARKER) {
            in_block = true;
            block_lines.push(line);
            continue;
        }
        if in_block {
            block_lines.push(line);
            if trimmed.starts_with(END_MARKER) {
                in_block = false;
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("# latency") {
                pending_latency = rest.trim().trim_end_matches("ms").trim().parse().ok();
                continue;
            }
            if trimmed.starts_with('#') || trimmed.is_empty() {
                continue;
            }
            let mut parts = trimmed.split_whitespace();
            if let (Some(ip), Some(domain)) = (parts.next(), parts.next()) {
                if let Ok(ip) = ip.parse::<IpAddr>() {
                    entries.push(HostsEntry {
                        domain: domain.to_string(),
                        ip,
                        latency_ms: pending_latency.take().unwrap_or(0),
                    });
                }
            }
            pending_latency = None;
        }
    }

    Ok(crate::model::HostsState {
        path: path.display().to_string(),
        entries,
        block: block_lines.join("\n"),
        has_legacy_block,
    })
}

/// 刷新系统 DNS 缓存（Windows：`ipconfig /flushdns`，无窗口）。
#[cfg(windows)]
pub fn flush_dns() -> Result<(), HostsError> {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = Command::new("ipconfig")
        .args(["/flushdns"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| HostsError::Flush(e.to_string()))?;
    if output.status.success() {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let detail = if detail.is_empty() {
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    } else {
        detail
    };
    Err(HostsError::Flush(if detail.is_empty() {
        format!("退出码 {:?}", output.status.code())
    } else {
        detail
    }))
}

#[cfg(not(windows))]
pub fn flush_dns() -> Result<(), HostsError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GHDNS_BLOCK: &str =
        "\n# --- ghdns start ---\n# latency 50ms\n1.2.3.4 github.com\n# --- ghdns end ---\n";
    const DNSPICK_BLOCK: &str = "\n# --- dnspick start 2026-01-01 00:00:00 ---\n# latency 15ms\n5.6.7.8 github.com\n# --- dnspick end ---\n";

    fn entry(domain: &str, ip: &str, ms: u64) -> HostsEntry {
        HostsEntry {
            domain: domain.to_string(),
            ip: ip.parse().unwrap(),
            latency_ms: ms,
        }
    }

    fn temp_hosts(name: &str, content: &[u8]) -> PathBuf {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ghdns-hosts-test-{}-{n}-{name}",
            std::process::id()
        ));
        fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn strip_removes_ghdns_block_and_keeps_the_rest() {
        let original = format!("# 备注说明{GHDNS_BLOCK}127.0.0.1 localhost\n");
        let (stripped, changed) = strip_blocks(original.as_bytes());
        assert!(changed);
        assert_eq!(
            stripped,
            b"# \xe5\xa4\x87\xe6\xb3\xa8\xe8\xaf\xb4\xe6\x98\x8e\n127.0.0.1 localhost\n"
        );
    }

    #[test]
    fn strip_removes_legacy_dnspick_block() {
        let original = format!("127.0.0.1 localhost{DNSPICK_BLOCK}10.0.0.1 other\n");
        let (stripped, changed) = strip_blocks(original.as_bytes());
        assert!(changed);
        assert_eq!(stripped, b"127.0.0.1 localhost\n10.0.0.1 other\n");
    }

    #[test]
    fn strip_keeps_crlf_and_non_ascii_bytes() {
        let original = format!("# \u{4e2d}\u{6587} comment\n{GHDNS_BLOCK}127.0.0.1 localhost\n")
            .replace('\n', "\r\n");
        let (stripped, changed) = strip_blocks(original.as_bytes());
        assert!(changed);
        assert_eq!(
            stripped,
            "# 中文 comment\r\n127.0.0.1 localhost\r\n".as_bytes()
        );
    }

    #[test]
    fn strip_without_block_returns_original_bytes() {
        let original = b"127.0.0.1 localhost\n# no block here\n";
        let (stripped, changed) = strip_blocks(original);
        assert!(!changed);
        assert_eq!(stripped, original);
    }

    #[test]
    fn strip_keeps_last_line_without_newline() {
        let original = format!("{GHDNS_BLOCK}10.0.0.1 other");
        let (stripped, changed) = strip_blocks(original.as_bytes());
        assert!(changed);
        assert_eq!(stripped, b"10.0.0.1 other");
    }

    #[test]
    fn strip_tolerates_unterminated_block() {
        let original = b"a\n# --- ghdns start ---\n1.1.1.1 x.com\n";
        let (stripped, changed) = strip_blocks(original);
        assert!(changed);
        assert_eq!(stripped, b"a\n");
    }

    #[test]
    fn strip_keeps_users_own_blank_line() {
        // 用户内容后的空行应保留，只去掉我们写入的那个分隔空行
        let original = format!("a\n\n{GHDNS_BLOCK}b\n");
        let (stripped, _) = strip_blocks(original.as_bytes());
        assert_eq!(stripped, b"a\n\nb\n");
    }

    #[test]
    fn write_then_read_then_clear() {
        let path = temp_hosts("write", b"127.0.0.1 localhost\n");
        let entries = vec![
            entry("github.com", "20.205.243.166", 50),
            entry("gist.github.com", "4.237.22.38", 61),
        ];
        write_block(&path, &entries).unwrap();

        let written = fs::read_to_string(&path).unwrap();
        assert!(written.starts_with("127.0.0.1 localhost\n"));
        assert!(
            written
                .contains("\n# --- ghdns start ---\n# latency 50ms\n20.205.243.166 github.com\n")
        );
        assert!(written.ends_with("# --- ghdns end ---\n"));

        let state = read_state(&path).unwrap();
        assert_eq!(state.entries, entries);
        assert!(!state.has_legacy_block);
        assert!(!state.block.is_empty());

        // 再次写入：旧区块被替换而不是叠加
        write_block(&path, &[entry("github.com", "1.1.1.1", 10)]).unwrap();
        let state = read_state(&path).unwrap();
        assert_eq!(state.entries.len(), 1);
        assert_eq!(state.entries[0].ip.to_string(), "1.1.1.1");
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches("# --- ghdns start ---").count(), 1);
        assert_eq!(text.matches("127.0.0.1 localhost").count(), 1);

        assert!(clear_blocks(&path).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), "127.0.0.1 localhost\n");
        // 没有区块时清除不改动文件
        assert!(!clear_blocks(&path).unwrap());
        assert!(read_state(&path).unwrap().entries.is_empty());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn write_replaces_legacy_block_and_uses_crlf() {
        let path = temp_hosts(
            "crlf",
            format!("127.0.0.1 localhost{DNSPICK_BLOCK}")
                .replace('\n', "\r\n")
                .as_bytes(),
        );
        write_block(&path, &[entry("github.com", "1.2.3.4", 5)]).unwrap();
        let written = fs::read_to_string(&path).unwrap();
        assert!(written.starts_with("127.0.0.1 localhost\r\n"));
        assert!(!written.contains("dnspick"));
        assert!(written.contains("\r\n# --- ghdns start ---\r\n"));
        assert!(!written.contains("\n\n") || written.contains("\r\n\r\n"));
        assert!(read_state(&path).unwrap().entries.len() == 1);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn write_to_empty_file_has_no_leading_blank_line() {
        let path = temp_hosts("empty", b"");
        write_block(&path, &[entry("a.com", "1.1.1.1", 1)]).unwrap();
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .starts_with("# --- ghdns start ---")
        );
        let _ = fs::remove_file(path);
    }

    #[test]
    fn write_rejects_empty_entries() {
        let path = temp_hosts("none", b"");
        assert!(matches!(
            write_block(&path, &[]),
            Err(HostsError::NoEntries)
        ));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn flush_dns_runs() {
        // 本机不一定有管理员权限；这里只断言不 panic，结果按环境而定
        let _ = flush_dns();
    }
}
