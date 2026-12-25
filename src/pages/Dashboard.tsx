import { Activity, Clock, FileCode2, History, Loader2, PencilLine } from "lucide-react"
import { useState } from "react"

import { DomainBestCard, type HostsMatch } from "@/components/dashboard/DomainBestCard"
import { IpTable } from "@/components/dashboard/IpTable"
import { RoundStatusBar, runRoundLabel } from "@/components/dashboard/RoundStatusBar"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import { formatDateTime } from "@/components/layout/ThemeToggle"
import { api, toErrorMessage } from "@/lib/tauri"
import type { HostsEntry } from "@/lib/types"
import { useAppStore } from "@/stores/app"
import { useRoundStore } from "@/stores/round"

function Kpi({ label, value, hint }: { label: string; value: string | number; hint?: string }) {
  return (
    <Card className="gap-1 py-4">
      <CardContent className="px-4">
        <div className="text-xs text-muted-foreground">{label}</div>
        <div className="mt-1 font-mono text-2xl tabular-nums tracking-tight">{value}</div>
        {hint && <div className="mt-0.5 truncate text-xs text-muted-foreground">{hint}</div>}
      </CardContent>
    </Card>
  )
}

/** 最优 IP 与 hosts 区块的关系：已指向该 IP / 指向别的 IP / 没有该域名。 */
function hostsMatchFor(entry: HostsEntry | undefined, ip: string): HostsMatch {
  if (!entry) return "none"
  return entry.ip === ip ? "written" : "stale"
}

/** 把当前最优 IP 写入 hosts：写入后刷新区块与历史并给出提示。 */
function useWriteHosts() {
  const notify = useAppStore((s) => s.notify)
  const refreshHosts = useAppStore((s) => s.refreshHosts)
  const refreshHistory = useAppStore((s) => s.refreshHistory)
  const [writing, setWriting] = useState(false)
  const writeHosts = async () => {
    setWriting(true)
    try {
      const result = await api.writeHosts()
      await Promise.all([refreshHosts(), refreshHistory()])
      if (result.changed) notify(result.flushed ? "hosts 已写入并刷新 DNS 缓存" : "hosts 已写入，但刷新 DNS 缓存失败")
      else notify("hosts 中已是最新的最优 IP，无需改动")
    } catch (e) {
      notify(toErrorMessage(e))
    } finally {
      setWriting(false)
    }
  }
  return { writing, writeHosts }
}

/** 仪表盘：状态条、KPI、每个域名的最优 IP、IP 明细表与本轮日志。 */
export function Dashboard() {
  const report = useRoundStore((s) => s.report)
  const lastReportAt = useRoundStore((s) => s.lastReportAt)
  const logs = useRoundStore((s) => s.logs)
  const hosts = useAppStore((s) => s.hosts)
  const autoWriteHosts = useAppStore((s) => s.settings.autoWriteHosts)
  const { writing, writeHosts } = useWriteHosts()

  const reachable = report ? new Set(report.ports.filter((p) => p.ok).map((p) => p.ip)).size : 0
  const avgBest = report && report.best.length > 0 ? report.best.reduce((a, b) => a + b.latencyMs, 0) / report.best.length : null

  // 最优 IP 卡片的附加信息：解析出该 IP 的 DNS 服务器，以及它与 hosts 区块的关系
  const sourceMap = new Map<string, string[]>()
  for (const d of report?.domains ?? []) {
    for (const e of d.entries) sourceMap.set(`${d.domain}|${e.ip}`, e.sources)
  }
  const hostsByDomain = new Map<string, HostsEntry>()
  for (const e of hosts?.entries ?? []) hostsByDomain.set(e.domain, e)
  const bestItems = (report?.best ?? []).map((best) => ({
    best,
    sources: sourceMap.get(`${best.domain}|${best.ip}`) ?? [],
    hostsMatch: hostsMatchFor(hostsByDomain.get(best.domain), best.ip),
  }))
  const pending = bestItems.filter((item) => item.hostsMatch !== "written").length
  const changeNote = report ? (report.changes.length > 0 ? `${report.changes.length} 个域名有变化` : "较上轮无变化") : null

  return (
    <div className="flex flex-col gap-4">
      <RoundStatusBar />

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Kpi label="可达 IP 数" value={reachable} hint={report ? `共解析 ${new Set(report.ports.map((p) => p.ip)).size} 个唯一 IP` : "尚未测试"} />
        <Kpi label="平均最优延迟" value={avgBest === null ? "—" : `${Math.round(avgBest)} ms`} hint={report ? `${report.best.length} 个域名有可达 IP` : undefined} />
        <Kpi label="hosts 条目数" value={hosts?.entries.length ?? 0} hint={hosts?.hasLegacyBlock ? "文件中残留 dnspick 旧区块" : undefined} />
        <Kpi label="本轮耗时" value={report ? `${(report.durationMs / 1000).toFixed(1)} s` : "—"} hint={lastReportAt ? `完成于 ${formatDateTime(lastReportAt)}` : undefined} />
      </div>

      <section aria-labelledby="best-title" className="flex flex-col gap-3">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-baseline gap-2">
            <h2 id="best-title" className="text-base font-semibold">
              最优 IP
            </h2>
            {report && (
              <span className="text-xs text-muted-foreground">
                第 {report.round} 轮 · {changeNote}
                {pending > 0 && ` · ${pending} 个待写入 hosts`}
              </span>
            )}
          </div>
          <Button size="sm" variant="outline" disabled={bestItems.length === 0 || writing} onClick={() => void writeHosts()}>
            {writing ? <Loader2 aria-hidden="true" className="animate-spin" /> : <PencilLine aria-hidden="true" />}
            重新写入 hosts
          </Button>
        </div>
        {report === null ? (
          <Card>
            <CardContent className="flex flex-col items-center gap-2 py-10 text-center text-muted-foreground">
              <Activity aria-hidden="true" className="size-8 opacity-60" />
              <p>还没有测试结果，点击右上角“{runRoundLabel(autoWriteHosts)}”开始一轮。</p>
            </CardContent>
          </Card>
        ) : report.best.length === 0 ? (
          <Card>
            <CardContent className="flex flex-col items-center gap-2 py-10 text-center text-muted-foreground">
              <Clock aria-hidden="true" className="size-8 opacity-60" />
              <p>本轮没有任何 IP 通过端口连通性测试。</p>
              <p className="text-xs">可在设置里调整端口，或在 DNS 服务器页更换测试服务器。</p>
            </CardContent>
          </Card>
        ) : (
          <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
            {bestItems.map(({ best, sources, hostsMatch }) => (
              <DomainBestCard key={best.domain} best={best} sources={sources} hostsMatch={hostsMatch} />
            ))}
          </div>
        )}
      </section>

      {report && (
        <section aria-labelledby="rows-title" className="flex flex-col gap-3">
          <div className="flex items-baseline gap-2">
            <h2 id="rows-title" className="text-base font-semibold">
              IP 明细
            </h2>
            <span className="text-xs text-muted-foreground">延迟为 TCP 连接耗时，点击“延迟”表头可排序</span>
          </div>
          <IpTable report={report} />
        </section>
      )}

      {logs.length > 0 && (
        <section aria-labelledby="log-title" className="flex flex-col gap-2">
          <div className="flex items-center gap-2">
            <History aria-hidden="true" className="size-4 text-muted-foreground" />
            <h2 id="log-title" className="text-base font-semibold">
              本轮日志
            </h2>
          </div>
          <pre className="max-h-48 overflow-auto rounded-lg border bg-muted/40 p-3 font-mono text-xs leading-relaxed">
            {logs.map((l, i) => (
              <div key={i} className={l.level === "warn" || l.level === "error" ? "text-amber-600 dark:text-amber-400" : "text-muted-foreground"}>
                [{l.level}] {l.message}
              </div>
            ))}
          </pre>
        </section>
      )}

      {hosts?.hasLegacyBlock && (
        <p className="flex items-center gap-2 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-700 dark:text-amber-300">
          <FileCode2 aria-hidden="true" className="size-4" />
          hosts 文件中还有 dnspick 的旧区块，下次写入或清除时会一并移除。
        </p>
      )}
    </div>
  )
}
