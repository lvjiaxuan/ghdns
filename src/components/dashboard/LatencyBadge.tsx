import { Check, X } from "lucide-react"

import { cn } from "@/lib/utils"

/** 延迟档位：<80ms 绿、<200ms 黄、其余红；失败灰。 */
export function latencyTone(ms: number | null): "good" | "ok" | "bad" | "fail" {
  if (ms === null) return "fail"
  if (ms < 80) return "good"
  if (ms < 200) return "ok"
  return "bad"
}

const TONE_CLASS: Record<ReturnType<typeof latencyTone>, string> = {
  good: "bg-emerald-500/12 text-emerald-700 dark:text-emerald-300",
  ok: "bg-amber-500/15 text-amber-700 dark:text-amber-300",
  bad: "bg-red-500/12 text-red-700 dark:text-red-300",
  fail: "bg-muted text-muted-foreground",
}

export function formatLatency(ms: number | null): string {
  if (ms === null) return "不可达"
  return ms < 100 ? `${ms.toFixed(1)} ms` : `${Math.round(ms)} ms`
}

/** 延迟徽标：颜色 + 数值/文字双编码，不单靠颜色表达状态。 */
export function LatencyBadge({ ms, className }: { ms: number | null; className?: string }) {
  const tone = latencyTone(ms)
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 font-mono text-xs tabular-nums",
        TONE_CLASS[tone],
        className,
      )}
    >
      {ms === null ? <X aria-hidden="true" className="size-3" /> : <Check aria-hidden="true" className="size-3" />}
      {formatLatency(ms)}
    </span>
  )
}
