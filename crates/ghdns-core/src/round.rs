//! 一轮测试的编排：并行查询各服务器 → 汇总唯一 IP → 测试端口延迟 → 选出最优 IP → 与上一轮比对。

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::sync::{Semaphore, mpsc, watch};

use crate::dns::{DnsClient, DnsError};
use crate::model::{
    BestChange, BestIp, ChangeKind, DnsServer, DomainIp, DomainReport, PortResult, RoundOptions,
    RoundReport, ServerReport,
};
use crate::ports;

/// 一轮测试的输入。
#[derive(Debug, Clone)]
pub struct RoundParams {
    pub round: u64,
    pub servers: Vec<DnsServer>,
    pub domains: Vec<String>,
    pub options: RoundOptions,
}

/// 一轮测试过程中对外广播的事件。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RoundEvent {
    Started {
        round: u64,
        servers: usize,
        domains: usize,
        total: u32,
    },
    Progress {
        domain: String,
        completed: u32,
        total: u32,
    },
    Log {
        level: &'static str,
        message: String,
    },
}

/// 单台服务器任务结束时交回的统计。
struct ServerOutcome {
    index: usize,
    total: u32,
    success: u32,
    total_latency: Duration,
    unreachable: bool,
    last_error: Option<String>,
    /// 按域名顺序排列的去重 IP。
    domain_ips: Vec<Vec<IpAddr>>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 执行一轮测试。`previous_best` 为上一轮的最优 IP（用于生成变化列表）；
/// `cancel` 被置为 `true` 时提前结束并返回 `None`。
pub async fn run_round(
    params: &RoundParams,
    previous_best: &[BestIp],
    mut cancel: watch::Receiver<bool>,
    events: mpsc::Sender<RoundEvent>,
) -> Option<RoundReport> {
    let started_at = now_ms();
    let started = Instant::now();
    let server_count = params.servers.len();
    let domain_count = params.domains.len();
    let per_server = (domain_count * params.options.queries_per_domain as usize) as u32;
    let total = per_server * server_count as u32;

    let _ = events
        .send(RoundEvent::Started {
            round: params.round,
            servers: server_count,
            domains: domain_count,
            total,
        })
        .await;

    if server_count == 0 || domain_count == 0 {
        let report = RoundReport {
            round: params.round,
            started_at,
            finished_at: now_ms(),
            duration_ms: 0,
            servers: Vec::new(),
            domains: Vec::new(),
            ports: Vec::new(),
            best: Vec::new(),
            changes: Vec::new(),
        };
        return Some(report);
    }

    let semaphore = Arc::new(Semaphore::new(params.options.concurrency));
    let (outcomes_tx, mut outcomes_rx) = mpsc::channel::<ServerOutcome>(server_count);
    let (progress_tx, mut progress_rx) = mpsc::channel::<(String, u32)>(256);

    let mut tasks: Vec<tokio::task::JoinHandle<()>> = Vec::with_capacity(server_count);
    for (index, server) in params.servers.iter().enumerate() {
        let server = server.clone();
        let domains = params.domains.clone();
        let options = params.options.clone();
        let semaphore = semaphore.clone();
        let outcomes_tx = outcomes_tx.clone();
        let progress_tx = progress_tx.clone();
        let mut cancel = cancel.clone();
        tasks.push(tokio::spawn(async move {
            let _permit = match semaphore.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };
            let outcome = run_server(
                index,
                &server,
                &domains,
                &options,
                &mut cancel,
                &progress_tx,
            )
            .await;
            let _ = outcomes_tx.send(outcome).await;
        }));
    }
    drop(outcomes_tx);

    // 进度事件聚合后统一广播，避免每台服务器各发一条
    let events_for_progress = events.clone();
    let progress_task = tokio::spawn(async move {
        let mut completed = 0u32;
        while let Some((domain, delta)) = progress_rx.recv().await {
            completed = (completed + delta).min(total);
            let _ = events_for_progress
                .send(RoundEvent::Progress {
                    domain,
                    completed,
                    total,
                })
                .await;
        }
    });

    let mut outcomes: Vec<Option<ServerOutcome>> = (0..server_count).map(|_| None).collect();
    let cancelled = loop {
        tokio::select! {
            outcome = outcomes_rx.recv() => match outcome {
                Some(o) => {
                    let index = o.index;
                    outcomes[index] = Some(o);
                }
                None => break false,
            },
            _ = cancel.changed() => {
                if *cancel.borrow() {
                    // 取消：直接中止各任务与进度聚合，不等它们自行退出
                    for task in tasks.drain(..) {
                        task.abort();
                    }
                    break true;
                }
            }
        }
    };
    drop(progress_tx);
    if cancelled {
        progress_task.abort();
    } else {
        let _ = progress_task.await;
    }

    if cancelled {
        return None;
    }

    let outcomes: Vec<ServerOutcome> = outcomes.into_iter().flatten().collect();
    let servers = params.servers.clone();
    let server_reports: Vec<ServerReport> = servers
        .iter()
        .zip(outcomes.iter())
        .map(|(s, o)| ServerReport {
            name: s.name.clone(),
            address: s.address.clone(),
            protocol: s.protocol,
            is_system: s.is_system,
            total: o.total,
            success: o.success,
            success_rate: if o.total == 0 {
                0.0
            } else {
                o.success as f64 / o.total as f64
            },
            avg_latency_ms: avg_ms(o.success, o.total_latency),
            score: score(o.success, o.total, o.total_latency),
            unreachable: o.unreachable,
            last_error: o.last_error.clone(),
            unique_ips: o
                .domain_ips
                .iter()
                .flatten()
                .collect::<std::collections::HashSet<_>>()
                .len(),
        })
        .collect();

    for o in outcomes.iter().filter(|o| o.unreachable) {
        let _ = events
            .send(RoundEvent::Log {
                level: "warn",
                message: format!(
                    "{} 不可达：{}",
                    servers[o.index].name,
                    o.last_error.as_deref().unwrap_or("未知原因")
                ),
            })
            .await;
    }

    // 按配置顺序合并各域名解析出的 IP，保证结果与服务器完成顺序无关
    let mut domains: Vec<DomainReport> = params
        .domains
        .iter()
        .map(|d| DomainReport {
            domain: d.clone(),
            entries: Vec::new(),
        })
        .collect();
    for (o, server) in outcomes.iter().zip(servers.iter()) {
        for (di, ips) in o.domain_ips.iter().enumerate() {
            let report = &mut domains[di];
            for ip in ips {
                if let Some(entry) = report.entries.iter_mut().find(|e| &e.ip == ip) {
                    if !entry.sources.contains(&server.name) {
                        entry.sources.push(server.name.clone());
                    }
                } else {
                    report.entries.push(DomainIp {
                        ip: *ip,
                        sources: vec![server.name.clone()],
                    });
                }
            }
        }
    }

    let mut unique: Vec<IpAddr> = Vec::new();
    for d in &domains {
        for e in &d.entries {
            if !unique.contains(&e.ip) {
                unique.push(e.ip);
            }
        }
    }

    let _ = events
        .send(RoundEvent::Log {
            level: "info",
            message: format!(
                "解析出 {} 个唯一 IP，开始测试 {} 个端口",
                unique.len(),
                params.options.ports.len()
            ),
        })
        .await;

    let port_results = ports::test_ports_cancellable(
        &unique,
        &params.options.ports,
        params.options.timeout,
        params.options.concurrency,
        cancel.clone(),
    )
    .await;
    if *cancel.borrow() {
        return None;
    }

    let best = select_best(&domains, &port_results, &params.options.ports);
    let changes = diff_best(&best, previous_best);

    let report = RoundReport {
        round: params.round,
        started_at,
        finished_at: now_ms(),
        duration_ms: started.elapsed().as_millis() as u64,
        servers: server_reports,
        domains,
        ports: port_results,
        best,
        changes,
    };
    Some(report)
}

fn avg_ms(success: u32, total_latency: Duration) -> Option<f64> {
    (success > 0).then(|| total_latency.as_secs_f64() * 1000.0 / success as f64)
}

/// `(1 / 平均秒延迟) * 成功率²`，平均延迟只统计成功查询。
fn score(success: u32, total: u32, total_latency: Duration) -> f64 {
    if success == 0 || total == 0 {
        return 0.0;
    }
    let rate = success as f64 / total as f64;
    let avg_secs = total_latency.as_secs_f64() / success as f64;
    if avg_secs <= 0.0 {
        return rate * rate;
    }
    (1.0 / avg_secs) * rate * rate
}

/// 等到取消信号；发送端已关闭时永久挂起（视为永不取消）。
pub(crate) async fn wait_cancelled(cancel: &mut watch::Receiver<bool>) {
    loop {
        if *cancel.borrow_and_update() {
            return;
        }
        if cancel.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_server(
    index: usize,
    server: &DnsServer,
    domains: &[String],
    options: &RoundOptions,
    cancel: &mut watch::Receiver<bool>,
    progress: &mpsc::Sender<(String, u32)>,
) -> ServerOutcome {
    let timeout = options.timeout;
    let queries = options.queries_per_domain;
    let mut outcome = ServerOutcome {
        index,
        total: 0,
        success: 0,
        total_latency: Duration::ZERO,
        unreachable: false,
        last_error: None,
        domain_ips: domains.iter().map(|_| Vec::new()).collect(),
    };

    let total = (domains.len() * queries as usize) as u32;
    if *cancel.borrow() {
        outcome.total = total;
        return outcome;
    }

    // 连接失败：所有查询记为失败，但仍然推进进度
    let mut client = match tokio::select! {
        r = DnsClient::connect(server, timeout) => r,
        _ = wait_cancelled(cancel) => {
            outcome.total = total;
            return outcome;
        }
    } {
        Ok(c) => c,
        Err(e) => {
            outcome.unreachable = true;
            outcome.last_error = Some(e.to_string());
            outcome.total = total;
            for d in domains {
                let _ = progress.send((d.clone(), queries)).await;
            }
            return outcome;
        }
    };

    // 预热：首个域名查一次，不计分，让 TLS/HTTP 握手不进入计时
    let mut consecutive: u32 = 0;
    if let Some(first) = domains.first() {
        if client.query(first, timeout).await.is_err() {
            consecutive = 1;
        }
    }

    for (di, domain) in domains.iter().enumerate() {
        for _ in 0..queries {
            if *cancel.borrow() {
                outcome.total = total;
                return outcome;
            }
            outcome.total += 1;

            if consecutive >= options.failure_threshold {
                let _ = progress.send((domain.clone(), 1)).await;
                continue;
            }

            let query = client.query(domain, timeout);
            let mut result = tokio::select! {
                r = query => r,
                _ = wait_cancelled(cancel) => {
                    outcome.total = total;
                    return outcome;
                }
            };
            // 只有非超时错误（如复用连接被对端关闭）才重连并重试一次；
            // 超时直接计失败，避免不可达服务器每条查询都等两次超时，也避免掩盖失败率
            if let Err(e) = &result {
                if !matches!(e, DnsError::Timeout) {
                    let reconnect = DnsClient::connect(server, timeout);
                    let reconnected = tokio::select! {
                        r = reconnect => r,
                        _ = wait_cancelled(cancel) => {
                            outcome.total = total;
                            return outcome;
                        }
                    };
                    result = match reconnected {
                        Ok(new_client) => {
                            client = new_client;
                            let query = client.query(domain, timeout);
                            tokio::select! {
                                r = query => r,
                                _ = wait_cancelled(cancel) => {
                                    outcome.total = total;
                                    return outcome;
                                }
                            }
                        }
                        // 重连失败时如实记录重连错误，不再拿旧连接硬试
                        Err(reconnect_err) => Err(reconnect_err),
                    };
                }
            }

            match result {
                Ok(q) => {
                    consecutive = 0;
                    outcome.success += 1;
                    outcome.total_latency += q.latency;
                    let ips = &mut outcome.domain_ips[di];
                    for ip in q.ips {
                        if !ips.contains(&ip) {
                            ips.push(ip);
                        }
                    }
                }
                Err(e) => {
                    consecutive += 1;
                    outcome.last_error = Some(e.to_string());
                    if consecutive >= options.failure_threshold {
                        outcome.unreachable = true;
                    }
                }
            }
            let _ = progress.send((domain.clone(), 1)).await;
        }
    }
    outcome
}

/// 每个域名取可达且延迟最低的 IP；延迟相同时取数值更小的 IP。
pub fn select_best(
    domains: &[DomainReport],
    port_results: &[PortResult],
    ports: &[u16],
) -> Vec<BestIp> {
    let mut by_target: BTreeMap<(IpAddr, u16), &PortResult> = BTreeMap::new();
    for p in port_results {
        by_target.entry((p.ip, p.port)).or_insert(p);
    }

    let mut best = Vec::new();
    for d in domains {
        let mut chosen: Option<BestIp> = None;
        for entry in &d.entries {
            let mut fastest: Option<(f64, u16)> = None;
            let mut reachable_ports = Vec::new();
            for port in ports {
                if let Some(pr) = by_target.get(&(entry.ip, *port)) {
                    if pr.ok {
                        reachable_ports.push(*port);
                        let latency = pr.latency_ms.unwrap_or(f64::MAX);
                        match fastest {
                            Some((l, _)) if l <= latency => {}
                            _ => fastest = Some((latency, *port)),
                        }
                    }
                }
            }
            let Some((latency_ms, port)) = fastest else {
                continue;
            };
            let candidate = BestIp {
                domain: d.domain.clone(),
                ip: entry.ip,
                latency_ms,
                port,
                reachable_ports,
            };
            let better = match &chosen {
                None => true,
                Some(cur) => {
                    candidate.latency_ms < cur.latency_ms
                        || (candidate.latency_ms == cur.latency_ms && candidate.ip < cur.ip)
                }
            };
            if better {
                chosen = Some(candidate);
            }
        }
        if let Some(c) = chosen {
            best.push(c);
        }
    }
    best
}

/// 与上一轮最优 IP 比对，生成变化列表（只列出有变化的域名）。
pub fn diff_best(best: &[BestIp], previous: &[BestIp]) -> Vec<BestChange> {
    let mut changes = Vec::new();
    let mut seen: HashMap<&str, ()> = HashMap::new();
    for b in best {
        seen.insert(b.domain.as_str(), ());
        let old = previous.iter().find(|p| p.domain == b.domain);
        if old.map(|p| p.ip) != Some(b.ip) {
            changes.push(BestChange {
                domain: b.domain.clone(),
                kind: if old.is_some() {
                    ChangeKind::Changed
                } else {
                    ChangeKind::Added
                },
                old_ip: old.map(|p| p.ip),
                new_ip: Some(b.ip),
            });
        }
    }
    for p in previous {
        if !seen.contains_key(p.domain.as_str()) {
            changes.push(BestChange {
                domain: p.domain.clone(),
                kind: ChangeKind::Removed,
                old_ip: Some(p.ip),
                new_ip: None,
            });
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(ip: &str, port: u16, ok: bool, ms: f64) -> PortResult {
        PortResult {
            ip: ip.parse().unwrap(),
            port,
            ok,
            latency_ms: ok.then_some(ms),
        }
    }

    fn domain_report(domain: &str, ips: &[&str]) -> DomainReport {
        DomainReport {
            domain: domain.to_string(),
            entries: ips
                .iter()
                .map(|ip| DomainIp {
                    ip: ip.parse().unwrap(),
                    sources: vec!["s".to_string()],
                })
                .collect(),
        }
    }

    #[test]
    fn best_is_lowest_latency_across_ports_with_ip_tiebreak() {
        let domains = vec![domain_report("a.com", &["1.1.1.1", "2.2.2.2", "3.3.3.1"])];
        let ports = vec![
            pr("1.1.1.1", 443, true, 50.0),
            pr("1.1.1.1", 22, true, 80.0),
            pr("2.2.2.2", 443, true, 50.0),
            pr("2.2.2.2", 22, false, 0.0),
            pr("3.3.3.1", 443, false, 0.0),
            pr("3.3.3.1", 22, true, 10.0),
        ];
        let best = select_best(&domains, &ports, &[443, 22]);
        // 3.3.3.1:22 最快
        assert_eq!(best.len(), 1);
        assert_eq!(best[0].ip.to_string(), "3.3.3.1");
        assert_eq!(best[0].port, 22);
        assert_eq!(best[0].reachable_ports, vec![22]);

        // 去掉 3.3.3.1 后，1.1.1.1 与 2.2.2.2 同为 50ms，取数值更小的 IP
        let best = select_best(&domains, &ports[..4], &[443, 22]);
        assert_eq!(best[0].ip.to_string(), "1.1.1.1");
        assert_eq!(best[0].port, 443);
        assert_eq!(best[0].reachable_ports, vec![443, 22]);
    }

    #[test]
    fn best_skips_domains_without_reachable_ip() {
        let domains = vec![
            domain_report("a.com", &["1.1.1.1"]),
            domain_report("b.com", &["2.2.2.2"]),
        ];
        let ports = vec![
            pr("1.1.1.1", 443, true, 30.0),
            pr("2.2.2.2", 443, false, 0.0),
        ];
        let best = select_best(&domains, &ports, &[443]);
        assert_eq!(best.len(), 1);
        assert_eq!(best[0].domain, "a.com");
    }

    fn best(domain: &str, ip: &str, ms: f64) -> BestIp {
        BestIp {
            domain: domain.to_string(),
            ip: ip.parse().unwrap(),
            latency_ms: ms,
            port: 443,
            reachable_ports: vec![443],
        }
    }

    #[test]
    fn diff_reports_added_changed_removed_only() {
        let prev = vec![
            best("a.com", "1.1.1.1", 10.0),
            best("b.com", "2.2.2.2", 10.0),
            best("c.com", "3.3.3.3", 10.0),
        ];
        let cur = vec![
            best("a.com", "1.1.1.1", 9.0),
            best("b.com", "9.9.9.9", 5.0),
            best("d.com", "4.4.4.4", 20.0),
        ];
        let changes = diff_best(&cur, &prev);
        let kinds: Vec<(&str, ChangeKind)> = changes
            .iter()
            .map(|c| (c.domain.as_str(), c.kind))
            .collect();
        assert_eq!(
            kinds,
            vec![
                ("b.com", ChangeKind::Changed),
                ("d.com", ChangeKind::Added),
                ("c.com", ChangeKind::Removed)
            ]
        );
        assert_eq!(
            changes[0].old_ip.map(|i| i.to_string()).as_deref(),
            Some("2.2.2.2")
        );
        assert_eq!(
            changes[0].new_ip.map(|i| i.to_string()).as_deref(),
            Some("9.9.9.9")
        );
        assert!(diff_best(&cur, &cur).is_empty());
        assert!(diff_best(&[], &[]).is_empty());
        // 首轮：全部算新增
        assert_eq!(diff_best(&cur, &[]).len(), 3);
    }

    #[test]
    fn score_matches_dnspick_formula() {
        let two_successes = Duration::from_millis(400);
        assert!((score(2, 4, two_successes) - (1.0 / 0.2) * 0.25).abs() < 1e-9);
        assert_eq!(score(0, 4, Duration::ZERO), 0.0);
        assert_eq!(avg_ms(0, Duration::from_millis(10)), None);
    }

    #[tokio::test]
    async fn timed_out_queries_are_not_retried() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        // 本地 UDP 黑洞：收包但不回包，查询必然超时。统计收到的报文数即可看出是否重试
        let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        let received = Arc::new(AtomicUsize::new(0));
        let counter = received.clone();
        let recv = tokio::spawn(async move {
            let mut buf = [0u8; 512];
            while socket.recv_from(&mut buf).await.is_ok() {
                counter.fetch_add(1, Ordering::SeqCst);
            }
        });

        let (events_tx, _events_rx) = mpsc::channel(16);
        let params = RoundParams {
            round: 1,
            servers: vec![DnsServer::new(
                "blackhole",
                addr.to_string(),
                crate::model::Protocol::Udp,
            )],
            domains: vec!["github.com".to_string()],
            options: RoundOptions {
                queries_per_domain: 1,
                timeout: Duration::from_millis(150),
                ..RoundOptions::default()
            },
        };
        let (_never_cancel, cancel) = watch::channel(false);
        let report = run_round(&params, &[], cancel, events_tx).await.unwrap();
        recv.abort();

        assert_eq!(report.servers[0].success, 0);
        // 预热 1 次 + 正式查询 1 次；若超时也重试则会是 3 次
        assert_eq!(received.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn round_is_cancelled_quickly() {
        let (tx, rx) = watch::channel(false);
        let (events_tx, _events_rx) = mpsc::channel(16);
        tx.send(true).unwrap();
        // 203.0.113.0/24 为文档保留地址，连接必然超时，这里用来验证取消能打断等待
        let params = RoundParams {
            round: 1,
            servers: vec![DnsServer::new(
                "dead",
                "203.0.113.1",
                crate::model::Protocol::Udp,
            )],
            domains: vec!["github.com".to_string()],
            options: RoundOptions {
                timeout: Duration::from_secs(30),
                ..RoundOptions::default()
            },
        };
        let started = Instant::now();
        let result = run_round(&params, &[], rx, events_tx).await;
        assert!(result.is_none());
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
