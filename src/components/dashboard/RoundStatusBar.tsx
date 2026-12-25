import { Loader2, Play, Square } from "lucide-react"

import { formatCountdown, formatTime, useNow } from "@/components/layout/ThemeToggle"
import { Button } from "@/components/ui/button"
import { api, toErrorMessage } from "@/lib/tauri"
import { useAppStore } from "@/stores/app"
import { useRoundStore } from "@/stores/round"

/** “立即测试”的文案：开启自动写入时如实说明会写 hosts（与托盘菜单一致）。 */
export function runRoundLabel(autoWriteHosts: boolean): string {
  return autoWriteHosts ? "测试并写入 hosts" : "立即测试"
}

/** 顶部状态条：空闲 / 测试中 / 轮询中、进度条、下次执行倒计时、立即测试 / 取消。 */
export function RoundStatusBar() {
  const { busy, round, started, progress } = useRoundStore()
  const poll = useAppStore((s) => s.poll)
  const notify = useAppStore((s) => s.notify)
  const runLabel = useAppStore((s) => runRoundLabel(s.settings.autoWriteHosts))

  const now = useNow(poll.running && !busy)
  const countdown = poll.nextRunAt && now ? formatCountdown(poll.nextRunAt - now) : null

  const total = started?.total ?? 0
  const completed = progress?.completed ?? 0
  const percent = total > 0 ? Math.min(100, Math.round((completed / total) * 100)) : 0

  let statusText: string
  if (busy && started) statusText = `第 ${round} 轮测试中 · ${completed}/${total}`
  else if (busy) statusText = `第 ${round} 轮测试中`
  else if (poll.running) statusText = `轮询中 · 每 ${poll.intervalMin} 分钟`
  else statusText = "空闲"

  return (
    <div className="flex flex-wrap items-center gap-3 rounded-lg border bg-card px-4 py-3">
      <span
        className={`inline-block size-2.5 rounded-full ${busy ? "animate-pulse bg-teal-400" : poll.running ? "bg-emerald-500" : "bg-zinc-400"}`}
        aria-hidden="true"
      />
      <span className="text-sm font-medium">{statusText}</span>

      {poll.running && !busy && poll.nextRunAt && (
        <span className="text-sm text-muted-foreground">
          下次 {formatTime(poll.nextRunAt)}（{countdown ?? "--:--"}）
        </span>
      )}

      {busy && (
        <div className="flex min-w-48 flex-1 items-center gap-3">
          <progress
            value={completed}
            max={total || 1}
            aria-label={`测试进度 ${percent}%`}
            className="h-2 flex-1 overflow-hidden rounded-full accent-primary [&::-webkit-progress-bar]:bg-muted [&::-webkit-progress-value]:rounded-full [&::-webkit-progress-value]:bg-primary [&::-webkit-progress-value]:transition-all"
          />
          <span className="w-10 text-right font-mono text-xs tabular-nums text-muted-foreground">{percent}%</span>
        </div>
      )}
      {busy && progress && (
        <span className="truncate text-xs text-muted-foreground" title={progress.domain}>
          正在查询 {progress.domain}
        </span>
      )}

      <div className="ml-auto flex items-center gap-2">
        <Button
          size="sm"
          disabled={busy}
          onClick={() => {
            api.runRound().catch((e) => notify(toErrorMessage(e)))
          }}
        >
          {busy ? <Loader2 aria-hidden="true" className="animate-spin" /> : <Play aria-hidden="true" />}
          {runLabel}
        </Button>
        {poll.running ? (
          <Button size="sm" variant="outline" onClick={() => api.stopPolling().catch((e) => notify(toErrorMessage(e)))}>
            <Square aria-hidden="true" />
            停止轮询
          </Button>
        ) : (
          <Button size="sm" variant="outline" onClick={() => api.startPolling().catch((e) => notify(toErrorMessage(e)))}>
            开始轮询
          </Button>
        )}
        {busy && (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => {
              void api.cancelRound()
            }}
          >
            取消
          </Button>
        )}
      </div>
    </div>
  )
}
