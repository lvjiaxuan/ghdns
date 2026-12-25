import { LatencyBadge } from "@/components/dashboard/LatencyBadge"
import { Badge } from "@/components/ui/badge"
import { Card, CardContent } from "@/components/ui/card"
import type { BestIp } from "@/lib/types"
import { cn } from "@/lib/utils"

/** 该域名的最优 IP 与 hosts 区块的关系。 */
export type HostsMatch = "written" | "stale" | "none"

const HOSTS_MATCH: Record<HostsMatch, { label: string; title: string; className: string }> = {
  written: { label: "已写入", title: "hosts 中该域名已指向这个 IP", className: "bg-emerald-500/12 text-emerald-700 dark:text-emerald-300" },
  stale: { label: "待更新", title: "hosts 中该域名指向的是另一个 IP，可重新写入", className: "bg-amber-500/15 text-amber-700 dark:text-amber-300" },
  none: { label: "未写入", title: "hosts 区块中没有该域名", className: "text-muted-foreground" },
}

interface Props {
  best: BestIp
  /** 解析出该 IP 的 DNS 服务器名称。 */
  sources: string[]
  hostsMatch: HostsMatch
}

/** 每个域名的最优 IP 卡片：只展示信息，写入 hosts 由区域标题栏统一操作。 */
export function DomainBestCard({ best, sources, hostsMatch }: Props) {
  const match = HOSTS_MATCH[hostsMatch]
  return (
    <Card className="gap-2 py-3">
      <CardContent className="flex flex-col gap-2 px-4">
        <div className="flex items-start justify-between gap-2">
          <div className="min-w-0">
            <div className="truncate font-medium" title={best.domain}>
              {best.domain}
            </div>
            <div className="text-xs text-muted-foreground">端口 {best.port}</div>
          </div>
          <Badge variant="outline" className={cn("shrink-0", match.className)} title={match.title}>
            {match.label}
          </Badge>
        </div>

        <div className="flex items-center gap-2">
          <code className="truncate font-mono text-lg tracking-tight select-all">{best.ip}</code>
          <LatencyBadge ms={best.latencyMs} />
        </div>

        <div className="truncate text-xs text-muted-foreground" title={sources.join("、")}>
          DNS：{sources.length > 0 ? sources.join("、") : "—"}
        </div>

        <div className="flex flex-wrap items-center gap-1">
          {best.reachablePorts.length > 0 ? (
            best.reachablePorts.map((p) => (
              <Badge
                key={p}
                variant="secondary"
                className={cn("font-mono text-[11px]", p === best.port && "bg-primary/15 text-primary")}
                title={p === best.port ? "延迟最低的端口" : undefined}
              >
                :{p}
              </Badge>
            ))
          ) : (
            <span className="text-xs text-muted-foreground">无可达端口</span>
          )}
        </div>
      </CardContent>
    </Card>
  )
}
