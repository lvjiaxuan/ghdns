import { useEffect, useState } from "react"

import { Sidebar } from "@/components/layout/Sidebar"
import { TooltipProvider } from "@/components/ui/tooltip"
import { api, subscribeAll, toErrorMessage } from "@/lib/tauri"
import { Dashboard } from "@/pages/Dashboard"
import { Domains } from "@/pages/Domains"
import { Hosts } from "@/pages/Hosts"
import { Servers } from "@/pages/Servers"
import { Settings } from "@/pages/Settings"
import { useAppStore } from "@/stores/app"
import { useRoundStore } from "@/stores/round"

/** 应用外壳：加载配置、订阅 Rust 事件、按页面渲染。 */
export default function App() {
  const page = useAppStore((s) => s.page)
  const loaded = useAppStore((s) => s.loaded)
  const loadError = useAppStore((s) => s.loadError)
  const notice = useAppStore((s) => s.notice)
  const [ready, setReady] = useState(false)

  useEffect(() => {
    let disposed = false
    const app = useAppStore.getState()
    const round = useRoundStore.getState()

    void app.loadAll()
    void api
      .getState()
      .then(async (s) => round.hydrate(s.round, s.hasReport, s.hasReport ? await api.getReport() : null))
      .catch((e) => app.notify(toErrorMessage(e)))

    void subscribeAll({
      onStarted: round.start,
      onProgress: round.setProgress,
      onLog: round.pushLog,
      onFinished: round.finish,
      onCancelled: round.cancel,
      onFailed: ({ message }) => {
        round.fail(message)
        app.notify(message)
      },
      onPollState: (poll) => app.setPoll(poll),
      onHostsUpdated: () => {
        void app.refreshHosts()
        void app.refreshHistory()
      },
    }).then((dispose) => {
      if (disposed) dispose()
      else setReady(true)
      return () => {
        disposed = true
        dispose()
      }
    })

    return () => {
      disposed = true
    }
  }, [])

  return (
    <TooltipProvider delayDuration={300}>
      <div className="flex h-full">
        <Sidebar />
        <main className="flex min-w-0 flex-1 flex-col overflow-y-auto">
          {!loaded ? (
            <div className="flex flex-1 items-center justify-center text-muted-foreground">正在加载…</div>
          ) : loadError ? (
            <div className="m-6 rounded-lg border border-destructive/40 bg-destructive/10 p-4 text-sm">读取配置失败：{loadError}</div>
          ) : (
            <div className="flex flex-col gap-4 p-6" aria-busy={!ready}>
              {page === "dashboard" && <Dashboard />}
              {page === "servers" && <Servers />}
              {page === "domains" && <Domains />}
              {page === "hosts" && <Hosts />}
              {page === "settings" && <Settings />}
            </div>
          )}
          <p role="status" aria-live="polite" className="sr-only">
            {notice ?? ""}
          </p>
        </main>
      </div>
    </TooltipProvider>
  )
}
