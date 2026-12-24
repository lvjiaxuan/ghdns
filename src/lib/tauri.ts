// Tauri 命令与事件的类型化封装。组件只依赖这里的函数，不直接碰 invoke/listen。
import { invoke } from "@tauri-apps/api/core"
import { listen, type UnlistenFn } from "@tauri-apps/api/event"

import type {
  AppConfig,
  AppState,
  DnsServer,
  HostsHistoryEntry,
  HostsState,
  RoundLog,
  RoundProgress,
  RoundReport,
  RoundStarted,
  Settings,
} from "./types"

export function toErrorMessage(e: unknown): string {
  if (typeof e === "string") return e
  if (e instanceof Error) return e.message
  try {
    return JSON.stringify(e)
  } catch {
    return String(e)
  }
}

// ---------- 命令 ----------
export const api = {
  getState: () => invoke<AppState>("get_state"),
  getReport: () => invoke<RoundReport | null>("get_report"),
  runRound: () => invoke<void>("run_round"),
  cancelRound: () => invoke<boolean>("cancel_round"),
  startPolling: (intervalMin?: number) => invoke<void>("start_polling", { intervalMin: intervalMin ?? null }),
  stopPolling: () => invoke<void>("stop_polling"),
  runNow: () => invoke<void>("run_now"),

  getConfig: () => invoke<AppConfig>("get_config"),
  saveConfig: (config: AppConfig) => invoke<AppConfig>("save_config", { config }),
  resetConfig: () => invoke<AppConfig>("reset_config"),
  getSystemServers: () => invoke<DnsServer[]>("get_system_servers"),

  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),

  getHosts: () => invoke<HostsState>("get_hosts"),
  writeHosts: () => invoke<{ changed: boolean; state: HostsState; flushed: boolean }>("write_hosts"),
  clearHosts: () => invoke<{ changed: boolean; state: HostsState; flushed: boolean }>("clear_hosts"),
  flushDns: () => invoke<void>("flush_dns"),
  getHistory: () => invoke<HostsHistoryEntry[]>("get_history"),
  restoreHistory: (id: string) => invoke<{ changed: boolean; state: HostsState; flushed: boolean }>("restore_history", { id }),
  openHostsFile: () => invoke<void>("open_hosts_file"),
  openConfigDir: () => invoke<void>("open_config_dir"),
}

// ---------- 事件 ----------
type Handler<T> = (payload: T) => void

export const events = {
  roundStarted: (cb: Handler<RoundStarted>) => listen<RoundStarted>("round:started", (e) => cb(e.payload)),
  roundProgress: (cb: Handler<RoundProgress>) => listen<RoundProgress>("round:progress", (e) => cb(e.payload)),
  roundLog: (cb: Handler<RoundLog>) => listen<RoundLog>("round:log", (e) => cb(e.payload)),
  roundFinished: (cb: Handler<{ report: RoundReport }>) => listen<{ report: RoundReport }>("round:finished", (e) => cb(e.payload)),
  roundCancelled: (cb: Handler<{ round: number }>) => listen<{ round: number }>("round:cancelled", (e) => cb(e.payload)),
  roundFailed: (cb: Handler<{ round: number; message: string }>) => listen<{ round: number; message: string }>("round:failed", (e) => cb(e.payload)),
  pollState: (cb: Handler<{ running: boolean; intervalMin: number; nextRunAt: number | null }>) =>
    listen<{ running: boolean; intervalMin: number; nextRunAt: number | null }>("poll:state", (e) => cb(e.payload)),
  hostsUpdated: (cb: Handler<{ block: string; entries: HostsState["entries"]; updatedAt: number }>) =>
    listen<{ block: string; entries: HostsState["entries"]; updatedAt: number }>("hosts:updated", (e) => cb(e.payload)),
}

/** 一次性订阅全部事件并返回取消函数。 */
export function subscribeAll(handlers: {
  onStarted?: Handler<RoundStarted>
  onProgress?: Handler<RoundProgress>
  onLog?: Handler<RoundLog>
  onFinished?: Handler<RoundReport>
  onCancelled?: Handler<{ round: number }>
  onFailed?: Handler<{ round: number; message: string }>
  onPollState?: Handler<{ running: boolean; intervalMin: number; nextRunAt: number | null }>
  onHostsUpdated?: Handler<{ block: string; entries: HostsState["entries"]; updatedAt: number }>
}): Promise<() => void> {
  const unlisteners: UnlistenFn[] = []
  const pending: Promise<void>[] = []
  const track = (p: Promise<UnlistenFn>) => pending.push(p.then((u) => void unlisteners.push(u)))
  if (handlers.onStarted) track(events.roundStarted(handlers.onStarted))
  if (handlers.onProgress) track(events.roundProgress(handlers.onProgress))
  if (handlers.onLog) track(events.roundLog(handlers.onLog))
  if (handlers.onFinished) track(events.roundFinished((p) => handlers.onFinished?.(p.report)))
  if (handlers.onCancelled) track(events.roundCancelled(handlers.onCancelled))
  if (handlers.onFailed) track(events.roundFailed(handlers.onFailed))
  if (handlers.onPollState) track(events.pollState(handlers.onPollState))
  if (handlers.onHostsUpdated) track(events.hostsUpdated(handlers.onHostsUpdated))
  return Promise.all(pending).then(
    () => () => {
      for (const u of unlisteners) u()
    },
    () => () => {},
  )
}
