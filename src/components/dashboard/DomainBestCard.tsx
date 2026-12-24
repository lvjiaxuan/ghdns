import { Copy, PencilLine, TrendingDown, TrendingUp } from "lucide-react"

import { LatencyBadge } from "@/components/dashboard/LatencyBadge"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import { api, toErrorMessage } from "@/lib/tauri"
import { useAppStore } from "@/stores/app"
import type { BestChange, BestIp } from "@/lib/types"
import { cn } from "@/lib/utils"

const CHANGE_TEXT: Record<BestChange["kind"], { label: string; Icon: typeof TrendingUp; className: string }> = {
  added: { label: "新增", Icon: TrendingUp, className: "text-emerald-600 dark:text-emerald-400" },
  changed: { label: "变化", Icon: TrendingUp, className: "text-amber-600 dark:text-amber-400" },
  removed: { label: "失去", Icon: TrendingDown, className: "text-red-600 dark:text-red-400" },
}

interface Props {
  best: BestIp
  change?: BestChange
}

/** 每个域名的最优 IP 卡片。 */
export function DomainBestCard({ best, change }: Props) {
  const notify = useAppStore((s) => s.notify)
  const writeHosts = useWriteHosts()
  const changeInfo = change ? CHANGE_TEXT[change.kind] : null
  const ChangeIcon = changeInfo?.Icon

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(best.ip)
      notify(`已复制 ${best.ip}`)
    } catch {
      notify("复制失败")
    }
  }

  return (
    <Card className="gap-3 py-4">
      <CardContent className="flex flex-col gap-3 px-4">
        <div className="flex items-start justify-between gap-2">
          <div className="min-w-0">
            <div className="truncate font-medium" title={best.domain}>
              {best.domain}
            </div>
            <div className="text-xs text-muted-foreground">
              第 {best.port} 端口 · {changeInfo ? `较上轮${changeInfo.label}` : "较上轮无变化"}
            </div>
          </div>
          {changeInfo && ChangeIcon && (
            <Badge variant="outline" className={cn("shrink-0 gap-1", changeInfo.className)}>
              <ChangeIcon aria-hidden="true" className="size-3" />
              {changeInfo.label}
            </Badge>
          )}
        </div>

        <div className="flex items-center gap-2">
          <code className="truncate font-mono text-lg tracking-tight select-all">{best.ip}</code>
          <LatencyBadge ms={best.latencyMs} />
        </div>

        <div className="flex flex-wrap items-center gap-1">
          {best.reachablePorts.length > 0 ? (
            best.reachablePorts.map((p) => (
              <Badge key={p} variant="secondary" className={cn("font-mono text-[11px]", p === best.port && "bg-primary/15 text-primary")}>
                :{p}
              </Badge>
            ))
          ) : (
            <span className="text-xs text-muted-foreground">无可达端口</span>
          )}
        </div>

        <div className="flex items-center gap-2">
          <Button size="xs" variant="outline" onClick={copy}>
            <Copy aria-hidden="true" />
            复制 IP
          </Button>
          <Button size="xs" variant="outline" onClick={() => void writeHosts()}>
            <PencilLine aria-hidden="true" />
            写入 hosts
          </Button>
        </div>
      </CardContent>
    </Card>
  )
}

/** “写入 hosts”动作：写入后刷新区块并给出提示。 */
export function useWriteHosts() {
  const notify = useAppStore((s) => s.notify)
  const refreshHosts = useAppStore((s) => s.refreshHosts)
  const refreshHistory = useAppStore((s) => s.refreshHistory)
  return async () => {
    try {
      const result = await api.writeHosts()
      await Promise.all([refreshHosts(), refreshHistory()])
      if (result.changed) notify(result.flushed ? "hosts 已写入并刷新 DNS 缓存" : "hosts 已写入，但刷新 DNS 缓存失败")
      else notify("hosts 中已是最新的最优 IP，无需改动")
    } catch (e) {
      notify(toErrorMessage(e))
    }
  }
}
