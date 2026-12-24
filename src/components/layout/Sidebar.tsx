import { FileCode2, Globe, LayoutDashboard, Server, Settings as SettingsIcon } from "lucide-react"

import { ThemeToggle } from "@/components/layout/ThemeToggle"
import { getVersion } from "@tauri-apps/api/app"
import { useEffect, useState } from "react"

import { useAppStore, type Page } from "@/stores/app"
import { useRoundStore } from "@/stores/round"
import { cn } from "@/lib/utils"

const NAV: { page: Page; label: string; icon: typeof Server }[] = [
  { page: "dashboard", label: "仪表盘", icon: LayoutDashboard },
  { page: "servers", label: "DNS 服务器", icon: Server },
  { page: "domains", label: "域名", icon: Globe },
  { page: "hosts", label: "hosts", icon: FileCode2 },
  { page: "settings", label: "设置", icon: SettingsIcon },
]

/** 左侧导航：页面入口，底部为轮询状态灯、主题切换与版本号。 */
export function Sidebar() {
  const page = useAppStore((s) => s.page)
  const setPage = useAppStore((s) => s.setPage)
  const pollRunning = useAppStore((s) => s.poll.running)
  const busy = useRoundStore((s) => s.busy)
  const reportEmpty = useRoundStore((s) => s.report !== null && s.report.best.length === 0)
  const [version, setVersion] = useState("")

  useEffect(() => {
    getVersion().then(setVersion).catch(() => setVersion(""))
  }, [])

  const { dotClass, label } = busy
    ? { dotClass: "bg-teal-400 animate-pulse", label: "测试中" }
    : pollRunning
      ? { dotClass: "bg-emerald-500", label: "轮询中" }
      : reportEmpty
        ? { dotClass: "bg-red-500", label: "上轮无可达 IP" }
        : { dotClass: "bg-zinc-400", label: "空闲" }

  return (
    <aside className="flex w-52 shrink-0 flex-col border-r bg-sidebar text-sidebar-foreground">
      <div className="flex h-14 items-center gap-2 px-4">
        <img src="/app-icon.png" alt="" width={24} height={24} className="rounded-md" aria-hidden="true" />
        <span className="text-base font-semibold tracking-tight">ghdns</span>
      </div>

      <nav aria-label="主导航" className="flex flex-1 flex-col gap-1 px-2 py-2">
        {NAV.map(({ page: id, label, icon: Icon }) => (
          <button
            key={id}
            type="button"
            onClick={() => setPage(id)}
            aria-current={page === id ? "page" : undefined}
            className={cn(
              "flex h-9 items-center gap-2.5 rounded-md px-3 text-sm text-sidebar-foreground/80 outline-none transition-colors hover:bg-sidebar-accent hover:text-sidebar-accent-foreground focus-visible:ring-[3px] focus-visible:ring-ring/50",
              page === id && "bg-sidebar-accent font-medium text-sidebar-accent-foreground",
            )}
          >
            <Icon aria-hidden="true" className="size-4" />
            {label}
          </button>
        ))}
      </nav>

      <div className="flex items-center gap-2 border-t px-4 py-3 text-xs text-muted-foreground">
        <span className={cn("inline-block size-2.5 rounded-full", dotClass)} aria-hidden="true" />
        <span className="flex-1 truncate">
          {label}
          {pollRunning && !busy && " · 运行中"}
        </span>
        <ThemeToggle />
      </div>
      {version && <div className="px-4 pb-3 text-xs text-muted-foreground">v{version}</div>}
    </aside>
  )
}
