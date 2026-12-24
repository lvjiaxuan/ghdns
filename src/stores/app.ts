// 全局状态：页面切换、主题、配置、设置、轮询、hosts 与操作提示。
import { create } from "zustand"

import { api, toErrorMessage } from "@/lib/tauri"
import type { AppConfig, DnsServer, HostsHistoryEntry, HostsState, Settings, Theme } from "@/lib/types"

export type Page = "dashboard" | "servers" | "domains" | "hosts" | "settings"

interface AppStore {
  page: Page
  setPage: (page: Page) => void

  theme: Theme
  applyTheme: (theme: Theme) => void

  config: AppConfig
  systemServers: DnsServer[]
  settings: Settings
  loaded: boolean
  loadError: string | null
  loadAll: () => Promise<void>
  saveConfig: (config: AppConfig) => Promise<void>
  resetConfig: () => Promise<void>
  saveSettings: (settings: Settings) => Promise<void>

  poll: { running: boolean; intervalMin: number; nextRunAt: number | null }
  setPoll: (poll: { running: boolean; intervalMin: number; nextRunAt: number | null }) => void

  hosts: HostsState | null
  history: HostsHistoryEntry[]
  refreshHosts: () => Promise<void>
  refreshHistory: () => Promise<void>

  /** 一次性提示（role=status 区域显示），用于“已复制”等操作反馈 */
  notice: string | null
  notify: (message: string) => void
}

function resolveTheme(theme: Theme): boolean {
  const dark = theme === "dark" || (theme === "system" && window.matchMedia("(prefers-color-scheme: dark)").matches)
  document.documentElement.classList.toggle("dark", dark)
  localStorage.setItem("ghdns.theme", JSON.stringify(theme))
  return dark
}

export const useAppStore = create<AppStore>((set, get) => ({
  page: "dashboard",
  setPage: (page) => set({ page }),

  theme: "dark",
  applyTheme: (theme) => {
    resolveTheme(theme)
    set({ theme })
  },

  config: { servers: [], domains: [] },
  systemServers: [],
  settings: {
    pollIntervalMin: 5,
    ports: [443],
    queriesPerDomain: 3,
    timeoutMs: 2000,
    concurrency: 16,
    autoWriteHosts: false,
    notifyOnChange: true,
    includeSystemDns: true,
    closeToTray: true,
    theme: "dark",
  },
  loaded: false,
  loadError: null,
  loadAll: async () => {
    try {
      const [config, settings, systemServers, state, hosts, history] = await Promise.all([
        api.getConfig(),
        api.getSettings(),
        api.getSystemServers(),
        api.getState(),
        api.getHosts(),
        api.getHistory(),
      ])
      const savedTheme = localStorage.getItem("ghdns.theme")
      const theme: Theme = savedTheme ? (JSON.parse(savedTheme) as Theme) : settings.theme
      resolveTheme(theme)
      set({
        config,
        settings: { ...settings, theme },
        systemServers,
        poll: state.poll,
        hosts,
        history,
        theme,
        loaded: true,
        loadError: null,
      })
    } catch (e) {
      set({ loaded: true, loadError: toErrorMessage(e) })
    }
  },
  saveConfig: async (config) => {
    const saved = await api.saveConfig(config)
    set({ config: saved })
  },
  resetConfig: async () => {
    const saved = await api.resetConfig()
    set({ config: saved })
  },
  saveSettings: async (settings) => {
    const saved = await api.saveSettings(settings)
    set({ settings: saved })
    get().applyTheme(saved.theme)
  },

  poll: { running: false, intervalMin: 5, nextRunAt: null },
  setPoll: (poll) => set({ poll }),

  hosts: null,
  history: [],
  refreshHosts: async () => {
    set({ hosts: await api.getHosts() })
  },
  refreshHistory: async () => {
    set({ history: await api.getHistory() })
  },

  notice: null,
  notify: (message) => {
    set({ notice: message })
    window.setTimeout(() => {
      if (get().notice === message) set({ notice: null })
    }, 2500)
  },
}))
