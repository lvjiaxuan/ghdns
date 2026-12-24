// 当前一轮测试的进度、日志与最近一次结果。
import { create } from "zustand"

import type { RoundLog, RoundProgress, RoundReport, RoundStarted } from "@/lib/types"

interface RoundStore {
  round: number
  busy: boolean
  started: RoundStarted | null
  progress: RoundProgress | null
  logs: RoundLog[]
  report: RoundReport | null
  lastReportAt: number | null
  lastError: string | null
  start: (started: RoundStarted) => void
  setProgress: (progress: RoundProgress) => void
  pushLog: (log: RoundLog) => void
  finish: (report: RoundReport) => void
  cancel: () => void
  fail: (message: string) => void
  /** 用 get_state / get_report 的返回恢复状态（应用启动时） */
  hydrate: (round: number, hasReport: boolean, report: RoundReport | null) => void
}

export const useRoundStore = create<RoundStore>((set) => ({
  round: 0,
  busy: false,
  started: null,
  progress: null,
  logs: [],
  report: null,
  lastReportAt: null,
  lastError: null,
  start: (started) => set({ busy: true, started, progress: null, logs: [], lastError: null, round: started.round }),
  setProgress: (progress) => set({ progress }),
  pushLog: (log) => set((s) => ({ logs: [...s.logs.slice(-199), log] })),
  finish: (report) =>
    set({
      busy: false,
      started: null,
      progress: null,
      report,
      lastReportAt: report.finishedAt,
      round: report.round,
    }),
  cancel: () => set({ busy: false, started: null, progress: null }),
  fail: (message) => set({ busy: false, started: null, progress: null, lastError: message }),
  hydrate: (round, hasReport, report) =>
    set({ round, report: hasReport ? report : null, lastReportAt: hasReport ? (report?.finishedAt ?? null) : null }),
}))
