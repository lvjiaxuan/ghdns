//! DNS 查询：UDP / DoT / DoH / DoH3，基于 hickory 0.25。
//!
//! 每台服务器持有一个长连接客户端（UDP / DoT / DoH / DoH3 在一轮测试内复用），
//! 查询计时只覆盖一次 A 查询；非超时错误（如复用连接被关闭）才重连并重试一次。

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hickory_client::client::{Client, ClientHandle};
use hickory_client::{ClientError, ClientErrorKind};
use hickory_proto::h2::HttpsClientStreamBuilder;
use hickory_proto::h3::H3ClientStream;
use hickory_proto::op::ResponseCode;
use hickory_proto::rr::{DNSClass, Name, RData, RecordType};
use hickory_proto::runtime::TokioRuntimeProvider;
use hickory_proto::rustls::{client_config, tls_client_connect};
use hickory_proto::udp::UdpClientStream;
use hickory_proto::{ProtoError, ProtoErrorKind};
use thiserror::Error;
use tokio::net::lookup_host;

use crate::model::{DnsServer, Protocol};

#[derive(Debug, Error)]
pub enum DnsError {
    #[error("地址格式有误：{0}")]
    Address(String),
    #[error("无法解析服务器地址 {0}：{1}")]
    Resolve(String, String),
    #[error("连接失败：{0}")]
    Connect(String),
    #[error("域名格式有误：{0}")]
    Name(String),
    #[error("查询超时")]
    Timeout,
    #[error("查询出错：{0}")]
    Protocol(String),
    #[error("服务器返回 {0}")]
    Rcode(String),
    #[error("响应被截断")]
    Truncated,
}

/// 一次成功查询的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryResult {
    pub latency: Duration,
    /// 去重后的 A 记录，按出现顺序。
    pub ips: Vec<IpAddr>,
}

/// 服务器地址拆解后的连接信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// 主机名或 IP 字面量；DoT/DoH 用作 SNI。
    pub host: String,
    pub port: u16,
    /// HTTP 路径，仅 DoH / DoH3 使用。
    pub path: String,
}

/// 解析用户填写的服务器地址。UDP/DoT 接受 `host[:port]`，DoH/DoH3 接受完整 URL。
pub fn parse_address(server: &DnsServer) -> Result<Endpoint, DnsError> {
    let address = server.address.trim();
    if address.is_empty() {
        return Err(DnsError::Address("地址为空".to_string()));
    }

    match server.protocol {
        Protocol::Udp | Protocol::Dot => {
            let default_port = server.protocol.default_port();
            let body = strip_scheme(address, &["udp://", "tls://", "dot://"]);
            let (host, port) = split_host_port(body, default_port)?;
            check_host(&host)?;
            Ok(Endpoint {
                host,
                port,
                path: String::new(),
            })
        }
        Protocol::Doh | Protocol::Doh3 => {
            let body = strip_scheme(address, &["https://", "h3://", "http://"]);
            if body.contains("://") {
                return Err(DnsError::Address(format!("无法识别的 URL：{address}")));
            }
            let (authority, path) = match body.split_once('/') {
                Some((a, p)) => (a, format!("/{p}")),
                None => (body, String::new()),
            };
            let (host, port) = split_host_port(authority, 443)?;
            check_host(&host)?;
            let path = if path.is_empty() {
                "/dns-query".to_string()
            } else {
                path
            };
            Ok(Endpoint { host, port, path })
        }
    }
}

fn strip_scheme<'a>(address: &'a str, schemes: &[&str]) -> &'a str {
    for scheme in schemes {
        if let Some(rest) = address.strip_prefix(scheme) {
            return rest.trim_start_matches('/');
        }
    }
    address
}

/// 拆 `host[:port]`，兼容 `[IPv6]:port`。
fn split_host_port(body: &str, default_port: u16) -> Result<(String, u16), DnsError> {
    let body = body.trim_end_matches('/');
    if let Some(rest) = body.strip_prefix('[') {
        let (host, port) = rest
            .split_once(']')
            .ok_or_else(|| DnsError::Address(format!("IPv6 地址缺少右括号：{body}")))?;
        let port = match port.strip_prefix(':') {
            Some(p) => p
                .parse::<u16>()
                .map_err(|_| DnsError::Address(format!("端口无效：{body}")))?,
            None => default_port,
        };
        return Ok((host.to_string(), port));
    }
    if let Some((host, port)) = body.rsplit_once(':') {
        if !host.contains(':') && !host.is_empty() {
            let port = port
                .parse::<u16>()
                .map_err(|_| DnsError::Address(format!("端口无效：{body}")))?;
            return Ok((host.to_string(), port));
        }
    }
    if body.is_empty() || body.contains(['/', '?', '#']) {
        return Err(DnsError::Address(format!("无法识别的地址：{body}")));
    }
    Ok((body.to_string(), default_port))
}

fn check_host(host: &str) -> Result<(), DnsError> {
    if valid_host(host) {
        Ok(())
    } else {
        Err(DnsError::Address(format!("主机名无效：{host}")))
    }
}

/// 主机名或 IP 字面量是否合法：支持裸 IPv6 与带 `%scope` 的 IPv6。
fn valid_host(host: &str) -> bool {
    if host.is_empty() {
        return false;
    }
    if host.parse::<IpAddr>().is_ok() {
        return true;
    }
    if let Some((base, scope)) = host.split_once('%') {
        return base.parse::<std::net::Ipv6Addr>().is_ok()
            && !scope.is_empty()
            && scope
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    }
    let hostname = host.strip_suffix('.').unwrap_or(host);
    if hostname.is_empty() || hostname.len() > 253 {
        return false;
    }
    hostname.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    })
}

/// 把主机名解析为套接字地址，IPv4 优先；IP 字面量直接返回。
pub async fn resolve_endpoint(
    endpoint: &Endpoint,
    timeout: Duration,
) -> Result<SocketAddr, DnsError> {
    if let Ok(ip) = endpoint.host.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, endpoint.port));
    }
    let host = endpoint.host.clone();
    let lookup = lookup_host((host.clone(), endpoint.port));
    match tokio::time::timeout(timeout, lookup).await {
        Err(_) => Err(DnsError::Resolve(host, "解析超时".to_string())),
        Ok(Err(e)) => Err(DnsError::Resolve(host, e.to_string())),
        Ok(Ok(addrs)) => {
            let all: Vec<SocketAddr> = addrs.collect();
            all.iter()
                .find(|a| a.is_ipv4())
                .or_else(|| all.first())
                .copied()
                .ok_or_else(|| DnsError::Resolve(host, "没有解析到任何地址".to_string()))
        }
    }
}

/// 一台 DNS 服务器的长连接客户端。
#[derive(Clone)]
pub struct DnsClient {
    client: Client,
}

impl DnsClient {
    /// 建立连接。TCP 类协议在此完成握手，不计入查询耗时。
    pub async fn connect(server: &DnsServer, timeout: Duration) -> Result<Self, DnsError> {
        let endpoint = parse_address(server)?;
        let addr = tokio::time::timeout(timeout, resolve_endpoint(&endpoint, timeout))
            .await
            .map_err(|_| DnsError::Resolve(endpoint.host.clone(), "解析超时".to_string()))??;
        let provider = TokioRuntimeProvider::new();

        let connected = match server.protocol {
            // 各协议的后台任务类型不同，这里统一在分支内调度，只保留 Client 句柄
            Protocol::Udp => {
                let connect = UdpClientStream::builder(addr, provider)
                    .with_timeout(Some(timeout))
                    .build();
                tokio::time::timeout(timeout, Client::connect(connect))
                    .await
                    .map_err(|_| DnsError::Connect("握手超时".to_string()))?
                    .map(|(client, background)| {
                        tokio::spawn(background);
                        client
                    })
            }
            Protocol::Dot => {
                let (stream, handle) =
                    tls_client_connect(addr, endpoint.host, Arc::new(client_config()), provider);
                tokio::time::timeout(timeout, Client::with_timeout(stream, handle, timeout, None))
                    .await
                    .map_err(|_| DnsError::Connect("握手超时".to_string()))?
                    .map(|(client, background)| {
                        tokio::spawn(background);
                        client
                    })
            }
            Protocol::Doh => {
                let builder = HttpsClientStreamBuilder::with_client_config(
                    Arc::new(client_config()),
                    provider,
                );
                let connect = builder.build(addr, endpoint.host, endpoint.path);
                tokio::time::timeout(timeout, Client::connect(connect))
                    .await
                    .map_err(|_| DnsError::Connect("握手超时".to_string()))?
                    .map(|(client, background)| {
                        tokio::spawn(background);
                        client
                    })
            }
            Protocol::Doh3 => {
                let mut builder = H3ClientStream::builder();
                builder.crypto_config(client_config());
                let connect = builder.build(addr, endpoint.host, endpoint.path);
                tokio::time::timeout(timeout, Client::connect(connect))
                    .await
                    .map_err(|_| DnsError::Connect("握手超时".to_string()))?
                    .map(|(client, background)| {
                        tokio::spawn(background);
                        client
                    })
            }
        };

        // 后台任务负责收发与多路复用，已在各分支内调度
        connected
            .map_err(|e: ProtoError| DnsError::Connect(e.to_string()))
            .map(|client| Self { client })
    }

    /// 执行一次 A 查询并计时。
    pub async fn query(&self, domain: &str, timeout: Duration) -> Result<QueryResult, DnsError> {
        let name = domain_name(domain)?;
        let mut client = self.client.clone();
        let started = Instant::now();

        let response =
            match tokio::time::timeout(timeout, client.query(name, DNSClass::IN, RecordType::A))
                .await
            {
                Err(_) => return Err(DnsError::Timeout),
                Ok(Err(e)) => return Err(map_client_error(e)),
                Ok(Ok(r)) => r,
            };
        let latency = started.elapsed();

        if response.truncated() {
            return Err(DnsError::Truncated);
        }
        let rcode = response.response_code();
        if rcode != ResponseCode::NoError {
            return Err(DnsError::Rcode(rcode.to_string()));
        }

        let mut ips: Vec<IpAddr> = Vec::new();
        for record in response.answers() {
            if let RData::A(a) = record.data() {
                let ip = IpAddr::V4(a.0);
                if !ips.contains(&ip) {
                    ips.push(ip);
                }
            }
        }
        Ok(QueryResult { latency, ips })
    }
}

/// hickory 自身的超时（UDP 流内置 timeout 与外层 `tokio::time::timeout` 存在竞争）也归为
/// [`DnsError::Timeout`]，否则会被当作可重连重试的传输错误。
fn map_client_error(e: ClientError) -> DnsError {
    let timeout = match e.kind() {
        ClientErrorKind::Timeout => true,
        ClientErrorKind::Io(io) => io.kind() == std::io::ErrorKind::TimedOut,
        ClientErrorKind::Proto(proto) => {
            matches!(proto.kind(), ProtoErrorKind::Timeout)
                || matches!(proto.kind(), ProtoErrorKind::Io(io) if io.kind() == std::io::ErrorKind::TimedOut)
        }
        _ => false,
    };
    if timeout {
        DnsError::Timeout
    } else {
        DnsError::Protocol(e.to_string())
    }
}

/// 把域名转成 FQDN 形式的 `Name`。
pub fn domain_name(domain: &str) -> Result<Name, DnsError> {
    let trimmed = domain.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        return Err(DnsError::Name("域名为空".to_string()));
    }
    Name::from_ascii(format!("{trimmed}.")).map_err(|e| DnsError::Name(format!("{domain}：{e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(protocol: Protocol, address: &str) -> DnsServer {
        DnsServer::new("t", address, protocol)
    }

    fn endpoint(protocol: Protocol, address: &str) -> Endpoint {
        parse_address(&server(protocol, address)).unwrap()
    }

    #[test]
    fn parses_udp_addresses() {
        let e = endpoint(Protocol::Udp, "8.8.8.8");
        assert_eq!((e.host.as_str(), e.port), ("8.8.8.8", 53));
        let e = endpoint(Protocol::Udp, " dns.alidns.com:5353 ");
        assert_eq!((e.host.as_str(), e.port), ("dns.alidns.com", 5353));
        let e = endpoint(Protocol::Udp, "udp://9.9.9.9");
        assert_eq!((e.host.as_str(), e.port), ("9.9.9.9", 53));
        let e = endpoint(Protocol::Udp, "[::1]:53");
        assert_eq!((e.host.as_str(), e.port), ("::1", 53));
        let e = endpoint(Protocol::Udp, "2001:4860:4860::8888");
        assert_eq!((e.host.as_str(), e.port), ("2001:4860:4860::8888", 53));
        let e = endpoint(Protocol::Udp, "udp://[2001:db8::1]:5353");
        assert_eq!((e.host.as_str(), e.port), ("2001:db8::1", 5353));
    }

    #[test]
    fn parses_dot_addresses() {
        let e = endpoint(Protocol::Dot, "dns.google");
        assert_eq!((e.host.as_str(), e.port), ("dns.google", 853));
        let e = endpoint(Protocol::Dot, "tls://dns.quad9.net:853/");
        assert_eq!((e.host.as_str(), e.port), ("dns.quad9.net", 853));
    }

    #[test]
    fn parses_doh_urls() {
        let e = endpoint(Protocol::Doh, "https://dns.alidns.com/dns-query");
        assert_eq!(
            (e.host.as_str(), e.port, e.path.as_str()),
            ("dns.alidns.com", 443, "/dns-query")
        );
        let e = endpoint(Protocol::Doh3, "h3://dns.alidns.com/dns-query");
        assert_eq!(
            (e.host.as_str(), e.port, e.path.as_str()),
            ("dns.alidns.com", 443, "/dns-query")
        );
        let e = endpoint(Protocol::Doh, "https://doh.pub:8443");
        assert_eq!(
            (e.host.as_str(), e.port, e.path.as_str()),
            ("doh.pub", 8443, "/dns-query")
        );
        let e = endpoint(Protocol::Doh, "dns.alidns.com/dns-query");
        assert_eq!(
            (e.host.as_str(), e.port, e.path.as_str()),
            ("dns.alidns.com", 443, "/dns-query")
        );
    }

    #[test]
    fn rejects_bad_addresses() {
        assert!(parse_address(&server(Protocol::Udp, "")).is_err());
        assert!(parse_address(&server(Protocol::Udp, "8.8.8.8:99999")).is_err());
        assert!(parse_address(&server(Protocol::Udp, "8.8.8.8:abc")).is_err());
        assert!(parse_address(&server(Protocol::Doh, "ftp://x.com/dns-query")).is_err());
        assert!(parse_address(&server(Protocol::Udp, "[::1")).is_err());
        // 非法主机名与别的协议前缀
        assert!(parse_address(&server(Protocol::Udp, "tcp://1.1.1.1")).is_err());
        assert!(parse_address(&server(Protocol::Udp, "a b")).is_err());
        assert!(parse_address(&server(Protocol::Udp, "-bad.example")).is_err());
        assert!(parse_address(&server(Protocol::Udp, "bad..example")).is_err());
        assert!(parse_address(&server(Protocol::Doh, "https://exa mple.com/dns-query")).is_err());
    }

    #[test]
    fn domain_names_are_fqdn() {
        let n = domain_name("github.com").unwrap();
        assert_eq!(n.to_string(), "github.com.");
        assert!(domain_name("  ").is_err());
        assert!(domain_name("a b").is_err());
    }

    #[tokio::test]
    async fn resolve_ip_literal_without_network() {
        let e = endpoint(Protocol::Udp, "1.1.1.1");
        let addr = resolve_endpoint(&e, Duration::from_millis(500))
            .await
            .unwrap();
        assert_eq!(addr.to_string(), "1.1.1.1:53");
    }
}
