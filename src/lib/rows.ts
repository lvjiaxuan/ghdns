import type { IpRow, RoundReport } from "./types"

/** 把一轮结果展开成表格行：每个 `域名 × IP × 端口` 一行（与 Rust 侧 `RoundReport::ip_rows` 同口径）。 */
export function buildIpRows(report: RoundReport): IpRow[] {
  const portMap = new Map<string, { ok: boolean; latencyMs: number | null }>()
  for (const p of report.ports) portMap.set(`${p.ip}|${p.port}`, p)

  const portList = Array.from(new Set(report.ports.map((p) => p.port))).sort((a, b) => a - b)
  const best = new Set(report.best.map((b) => `${b.domain}|${b.ip}`))

  const rows: IpRow[] = []
  for (const d of report.domains) {
    for (const e of d.entries) {
      const source = e.sources.join(", ")
      for (const port of portList) {
        const pr = portMap.get(`${e.ip}|${port}`)
        rows.push({
          domain: d.domain,
          ip: e.ip,
          port,
          ok: pr?.ok ?? false,
          latencyMs: pr?.latencyMs ?? null,
          source,
          isBest: best.has(`${d.domain}|${e.ip}`),
        })
      }
    }
  }
  return rows
}
