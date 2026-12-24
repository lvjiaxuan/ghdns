import { useEffect, useState } from "react"
import { Monitor, Moon, Sun } from "lucide-react"

import { Button } from "@/components/ui/button"
import { useAppStore } from "@/stores/app"
import type { Theme } from "@/lib/types"

const CYCLE: Theme[] = ["dark", "light", "system"]
const LABEL: Record<Theme, string> = { dark: "深色", light: "浅色", system: "跟随系统" }

/** 切换主题：深色 → 浅色 → 跟随系统，并同步到设置。 */
export function ThemeToggle() {
  const theme = useAppStore((s) => s.theme)
  const applyTheme = useAppStore((s) => s.applyTheme)
  const saveSettings = useAppStore((s) => s.saveSettings)
  const settings = useAppStore((s) => s.settings)

  // 跟随系统时监听系统主题变化
  useEffect(() => {
    if (theme !== "system") return
    const mq = window.matchMedia("(prefers-color-scheme: dark)")
    const onChange = () => applyTheme("system")
    mq.addEventListener("change", onChange)
    return () => mq.removeEventListener("change", onChange)
  }, [theme, applyTheme])

  const next = CYCLE[(CYCLE.indexOf(theme) + 1) % CYCLE.length]
  const Icon = theme === "dark" ? Moon : theme === "light" ? Sun : Monitor

  return (
    <Button
      variant="ghost"
      size="icon-sm"
      aria-label={`主题：${LABEL[theme]}，点击切换为${LABEL[next]}`}
      title={`主题：${LABEL[theme]}（点击切换）`}
      onClick={() => {
        applyTheme(next)
        void saveSettings({ ...settings, theme: next })
      }}
    >
      <Icon aria-hidden="true" />
    </Button>
  )
}

/** 每秒更新的当前时间，用于倒计时；`active=false` 时不计时。 */
export function useNow(active = true): number | null {
  const [now, setNow] = useState<number | null>(() => (active ? Date.now() : null))
  useEffect(() => {
    if (!active) {
      setNow(null)
      return
    }
    setNow(Date.now())
    const id = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(id)
  }, [active])
  return now
}

/** 把倒计时毫秒数格式化为 mm:ss 或 hh:mm:ss。 */
export function formatCountdown(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000))
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  const s = total % 60
  const pad = (n: number) => n.toString().padStart(2, "0")
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`
}

export function formatTime(ms: number): string {
  return new Date(ms).toLocaleTimeString("zh-CN", { hour12: false })
}

export function formatDateTime(ms: number): string {
  return new Date(ms).toLocaleString("zh-CN", { hour12: false })
}
