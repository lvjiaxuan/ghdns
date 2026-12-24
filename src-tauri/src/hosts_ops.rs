//! hosts 文件操作与写入历史（`history.jsonl`）。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use ghdns_core::hosts;
use ghdns_core::model::{BestIp, HostsEntry, HostsState};

/// 历史记录文件最多保留的条数。
const HISTORY_LIMIT: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    /// Unix 时间戳（毫秒）
    pub at: u64,
    /// `write` = 写入区块，`clear` = 清除区块
    pub action: String,
    /// 本次操作写入（或清除掉）的区块原文
    pub block: String,
    pub entries: Vec<HostsEntry>,
}

fn history_path(data_dir: &Path) -> PathBuf {
    data_dir.join("history.jsonl")
}

/// 写入结果：是否真的改了文件。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostsWriteResult {
    pub changed: bool,
    pub state: HostsState,
    pub flushed: bool,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn read_hosts_state(hosts_path: &Path) -> Result<HostsState, String> {
    hosts::read_state(hosts_path).map_err(|e| e.to_string())
}

pub fn best_to_entries(best: &[BestIp]) -> Vec<HostsEntry> {
    best.iter()
        .map(|b| HostsEntry {
            domain: b.domain.clone(),
            ip: b.ip,
            latency_ms: b.latency_ms.round() as u64,
        })
        .collect()
}

/// 写入最优 IP。`force=false` 时若与当前区块条目相同则跳过（轮询自动写入用）。
/// 写入后刷新 DNS 缓存并记录历史，返回新的区块状态。
pub fn write_best(
    data_dir: &Path,
    hosts_path: &Path,
    best: &[BestIp],
    force: bool,
) -> Result<HostsWriteResult, String> {
    let entries = best_to_entries(best);
    if entries.is_empty() {
        return Err("没有可写入的最优 IP，请先完成一轮测试".to_string());
    }

    let before = read_hosts_state(hosts_path)?;
    if !force && before.entries == entries {
        return Ok(HostsWriteResult {
            changed: false,
            state: before,
            flushed: true,
        });
    }

    hosts::write_block(hosts_path, &entries).map_err(|e| e.to_string())?;
    let flushed = hosts::flush_dns().is_ok();
    let state = read_hosts_state(hosts_path)?;
    append_history(
        data_dir,
        HistoryEntry {
            id: new_id(),
            at: now_ms(),
            action: "write".to_string(),
            block: state.block.clone(),
            entries,
        },
    )?;
    Ok(HostsWriteResult {
        changed: true,
        state,
        flushed,
    })
}

/// 仅剥离 ghdns / dnspick 区块。
pub fn clear_blocks(data_dir: &Path, hosts_path: &Path) -> Result<HostsWriteResult, String> {
    let before = read_hosts_state(hosts_path)?;
    let changed = hosts::clear_blocks(hosts_path).map_err(|e| e.to_string())?;
    let flushed = hosts::flush_dns().is_ok();
    let state = read_hosts_state(hosts_path)?;
    if changed {
        append_history(
            data_dir,
            HistoryEntry {
                id: new_id(),
                at: now_ms(),
                action: "clear".to_string(),
                block: before.block.clone(),
                entries: before.entries.clone(),
            },
        )?;
    }
    Ok(HostsWriteResult {
        changed,
        state,
        flushed,
    })
}

/// 恢复某条历史：把当时的条目重新写回 hosts。
pub fn restore_history(
    data_dir: &Path,
    hosts_path: &Path,
    id: &str,
) -> Result<HostsWriteResult, String> {
    let history = read_history(data_dir)?;
    let entry = history
        .iter()
        .rev()
        .find(|h| h.id == id && h.action == "write")
        .ok_or_else(|| format!("没有找到可恢复的记录：{id}"))?;
    let entries = entry.entries.clone();
    if entries.is_empty() {
        return Err("该记录没有可恢复的条目".to_string());
    }
    hosts::write_block(hosts_path, &entries).map_err(|e| e.to_string())?;
    let flushed = hosts::flush_dns().is_ok();
    let state = read_hosts_state(hosts_path)?;
    append_history(
        data_dir,
        HistoryEntry {
            id: new_id(),
            at: now_ms(),
            action: "write".to_string(),
            block: state.block.clone(),
            entries,
        },
    )?;
    Ok(HostsWriteResult {
        changed: true,
        state,
        flushed,
    })
}

pub fn read_history(data_dir: &Path) -> Result<Vec<HistoryEntry>, String> {
    let path = history_path(data_dir);
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    Ok(text
        .lines()
        .filter_map(|line| serde_json::from_str::<HistoryEntry>(line).ok())
        .collect())
}

fn append_history(data_dir: &Path, entry: HistoryEntry) -> Result<(), String> {
    let mut history = read_history(data_dir)?;
    history.push(entry);
    if history.len() > HISTORY_LIMIT {
        let keep_from = history.len() - HISTORY_LIMIT;
        history.drain(..keep_from);
    }
    fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let path = history_path(data_dir);
    let mut tmp = path.clone();
    tmp.set_extension("jsonl.tmp");
    let mut file = fs::File::create(&tmp).map_err(|e| e.to_string())?;
    for h in &history {
        let line = serde_json::to_string(h).map_err(|e| e.to_string())?;
        file.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
        file.write_all(b"\n").map_err(|e| e.to_string())?;
    }
    drop(file);
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(())
}

fn new_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{n}", now_ms())
}
