// 与 crates/ghdns-core/src/model.rs 中的结构体一一对应（Rust 侧序列化为 camelCase）。

export type Protocol = "udp" | "dot" | "doh" | "doh3"

export interface DnsServer {
  name: string
  address: string
  protocol: Protocol
  enabled: boolean
  isSystem: boolean
}

export interface Domain {
  name: string
  category: string
  enabled: boolean
}

export type Theme = "dark" | "light" | "system"

export interface Settings {
  pollIntervalMin: number
  ports: number[]
  queriesPerDomain: number
  timeoutMs: number
  concurrency: number
  autoWriteHosts: boolean
  notifyOnChange: boolean
  includeSystemDns: boolean
  closeToTray: boolean
  theme: Theme
}

export interface AppConfig {
  servers: DnsServer[]
  domains: Domain[]
}

export interface ServerReport {
  name: string
  address: string
  protocol: Protocol
  isSystem: boolean
  total: number
  success: number
  successRate: number
  avgLatencyMs: number | null
  score: number
  unreachable: boolean
  lastError: string | null
  uniqueIps: number
}

export interface DomainIp {
  ip: string
  sources: string[]
}

export interface DomainReport {
  domain: string
  entries: DomainIp[]
}

export interface PortResult {
  ip: string
  port: number
  ok: boolean
  latencyMs: number | null
}

export interface BestIp {
  domain: string
  ip: string
  latencyMs: number
  port: number
  reachablePorts: number[]
}

export type ChangeKind = "added" | "removed" | "changed"

export interface BestChange {
  domain: string
  kind: ChangeKind
  oldIp: string | null
  newIp: string | null
}

export interface RoundReport {
  round: number
  startedAt: number
  finishedAt: number
  durationMs: number
  servers: ServerReport[]
  domains: DomainReport[]
  ports: PortResult[]
  best: BestIp[]
  changes: BestChange[]
}

export interface IpRow {
  domain: string
  ip: string
  port: number
  ok: boolean
  latencyMs: number | null
  source: string
  isBest: boolean
}

export interface HostsEntry {
  domain: string
  ip: string
  latencyMs: number
}

export interface HostsState {
  path: string
  entries: HostsEntry[]
  block: string
  hasLegacyBlock: boolean
}

export interface HostsHistoryEntry {
  id: string
  /** Unix 时间戳（毫秒） */
  at: number
  action: "write" | "clear"
  /** 本次操作写入（或清除掉）的区块原文 */
  block: string
  entries: HostsEntry[]
}

export interface PollState {
  running: boolean
  intervalMin: number
  /** Unix 时间戳（毫秒），未运行时为 null */
  nextRunAt: number | null
}

export interface AppState {
  round: number
  busy: boolean
  poll: PollState
  hasReport: boolean
  lastReportAt: number | null
}

/** 单轮测试的进度。 */
export interface RoundProgress {
  domain: string
  completed: number
  total: number
}

export interface RoundLog {
  level: "trace" | "debug" | "info" | "warn" | "error"
  message: string
}

export interface RoundStarted {
  round: number
  servers: number
  domains: number
  total: number
}
