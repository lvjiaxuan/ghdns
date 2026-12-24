//! 读取系统当前使用的 DNS 服务器（仅 IPv4）。

use std::collections::HashSet;
use std::net::IpAddr;

use ipconfig::{OperStatus, get_adapters};

/// 返回所有处于连接状态的网卡的 IPv4 DNS 服务器，按出现顺序去重。
/// 取不到时返回空列表并记录一条日志，不影响后续流程。
pub fn system_dns_servers() -> Vec<IpAddr> {
    let adapters = match get_adapters() {
        Ok(a) => a,
        Err(e) => {
            tracing::warn!(error = %e, "读取系统 DNS 失败");
            return Vec::new();
        }
    };

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for adapter in adapters
        .iter()
        .filter(|a| a.oper_status() == OperStatus::IfOperStatusUp)
    {
        for ip in adapter.dns_servers().iter().filter(|ip| ip.is_ipv4()) {
            if seen.insert(*ip) {
                out.push(*ip);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_ipv4_only_without_duplicates() {
        let servers = system_dns_servers();
        assert!(servers.iter().all(|ip| ip.is_ipv4()));
        let mut unique = servers.clone();
        unique.dedup();
        assert_eq!(unique.len(), servers.len());
    }
}
