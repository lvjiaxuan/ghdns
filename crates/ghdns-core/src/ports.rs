//! `IP × 端口` 的 TCP 连接延迟测试。

use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use tokio::net::TcpStream;
use tokio::sync::{Semaphore, watch};

use crate::model::PortResult;

/// 对每个 `(IP, 端口)` 做一次 TCP connect，返回连接耗时。并发由信号量限制。
/// 结果按 `(IP, 端口)` 排序；输入里重复的组合只测一次。
pub async fn test_ports(
    ips: &[IpAddr],
    ports: &[u16],
    timeout: Duration,
    concurrency: usize,
) -> Vec<PortResult> {
    let (_never_cancel, cancel) = watch::channel(false);
    test_ports_cancellable(ips, ports, timeout, concurrency, cancel).await
}

/// 同 [`test_ports`]，但 `cancel` 置为 `true` 时未完成的连接全部记为失败并立即返回。
pub async fn test_ports_cancellable(
    ips: &[IpAddr],
    ports: &[u16],
    timeout: Duration,
    concurrency: usize,
    cancel: watch::Receiver<bool>,
) -> Vec<PortResult> {
    let mut targets: Vec<(IpAddr, u16)> = Vec::with_capacity(ips.len() * ports.len());
    for ip in ips {
        for port in ports {
            let t = (*ip, *port);
            if !targets.contains(&t) {
                targets.push(t);
            }
        }
    }
    targets.sort_unstable();

    let semaphore = std::sync::Arc::new(Semaphore::new(concurrency.max(1)));
    let mut handles = Vec::with_capacity(targets.len());
    for (ip, port) in targets {
        let semaphore = semaphore.clone();
        let mut cancel = cancel.clone();
        handles.push(tokio::spawn(async move {
            let started = Instant::now();
            let connected = tokio::select! {
                permit = semaphore.acquire_owned() => {
                    let _permit = permit.ok();
                    tokio::select! {
                        r = tokio::time::timeout(timeout, TcpStream::connect(SocketAddr::new(ip, port))) => r.is_ok_and(|r| r.is_ok()),
                        _ = wait_cancelled(&mut cancel) => false,
                    }
                }
                _ = wait_cancelled(&mut cancel) => false,
            };
            PortResult {
                ip,
                port,
                ok: connected,
                latency_ms: connected.then(|| started.elapsed().as_secs_f64() * 1000.0),
            }
        }));
    }

    let mut results = Vec::with_capacity(handles.len());
    for h in handles {
        match h.await {
            Ok(r) => results.push(r),
            Err(e) => tracing::warn!(error = %e, "端口测试任务异常退出"),
        }
    }
    results
}

use crate::round::wait_cancelled;

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn loopback_port_is_reachable_and_refused_port_is_not() {
        // 监听一个临时端口（必然可连），再找一个没人监听的端口
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = listener.local_addr().unwrap().port();
        let closed = {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let p = l.local_addr().unwrap().port();
            drop(l);
            p
        };
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        let results = test_ports(&[ip], &[open, closed], Duration::from_millis(2000), 2).await;
        assert_eq!(results.len(), 2);
        let by_port = |p: u16| results.iter().find(|r| r.port == p).unwrap();
        assert!(by_port(open).ok);
        assert!(by_port(open).latency_ms.is_some());
        assert!(!by_port(closed).ok);
        assert!(by_port(closed).latency_ms.is_none());
    }

    #[tokio::test]
    async fn unreachable_address_times_out_instead_of_hanging() {
        // 203.0.113.0/24 为文档保留地址，正常网络下不可达
        let ip: IpAddr = "203.0.113.1".parse().unwrap();
        let started = Instant::now();
        let results = test_ports(&[ip], &[443], Duration::from_millis(300), 1).await;
        assert!(!results[0].ok);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn cancel_stops_waiting_connections() {
        let ip: IpAddr = "203.0.113.1".parse().unwrap();
        let (tx, rx) = watch::channel(false);
        tx.send(true).unwrap();
        let started = Instant::now();
        let results = test_ports_cancellable(&[ip], &[443], Duration::from_secs(30), 1, rx).await;
        assert!(!results[0].ok);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn duplicate_inputs_are_tested_once() {
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        let results = test_ports(&[ip, ip], &[1, 1], Duration::from_millis(200), 1).await;
        assert_eq!(results.len(), 1);
    }
}
