import { Eraser, FolderOpen, History, RefreshCw, Save } from "lucide-react"
import { useState } from "react"

import { formatDateTime } from "@/components/layout/ThemeToggle"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { Textarea } from "@/components/ui/textarea"
import { api, toErrorMessage } from "@/lib/tauri"
import { useAppStore } from "@/stores/app"
import { useRoundStore } from "@/stores/round"

/** hosts 页：路径、区块预览、写入 / 清除 / 打开文件 / 刷新缓存、历史与恢复。 */
export function Hosts() {
  const hosts = useAppStore((s) => s.hosts)
  const history = useAppStore((s) => s.history)
  const refreshHosts = useAppStore((s) => s.refreshHosts)
  const refreshHistory = useAppStore((s) => s.refreshHistory)
  const notify = useAppStore((s) => s.notify)
  const hasBest = useRoundStore((s) => (s.report?.best.length ?? 0) > 0)
  const [busy, setBusy] = useState(false)

  const run = async (fn: () => Promise<unknown>, success: string) => {
    setBusy(true)
    try {
      await fn()
      await Promise.all([refreshHosts(), refreshHistory()])
      notify(success)
    } catch (e) {
      notify(toErrorMessage(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <Card>
        <CardHeader className="flex-row items-start justify-between">
          <div className="flex flex-col gap-1">
            <CardTitle>hosts 文件</CardTitle>
            <CardDescription className="font-mono text-xs">{hosts?.path ?? "读取中…"}</CardDescription>
          </div>
          <div className="flex flex-wrap gap-2">
            <Button size="sm" disabled={!hasBest || busy} onClick={() => void run(api.writeHosts, "hosts 已写入")}>
              <Save aria-hidden="true" />
              写入最优 IP
            </Button>
            <Button size="sm" variant="outline" disabled={busy || !hosts || hosts.entries.length === 0} onClick={() => void run(api.clearHosts, "已清除 ghdns 区块")}>
              <Eraser aria-hidden="true" />
              清除 ghdns 区块
            </Button>
            <Button size="sm" variant="outline" onClick={() => api.openHostsFile().catch((e) => notify(toErrorMessage(e)))}>
              <FolderOpen aria-hidden="true" />
              打开文件
            </Button>
            <Button size="sm" variant="outline" disabled={busy} onClick={() => void run(api.flushDns, "DNS 缓存已刷新")}>
              <RefreshCw aria-hidden="true" />
              刷新 DNS 缓存
            </Button>
          </div>
        </CardHeader>
        <CardContent className="flex flex-col gap-3">
          <div className="flex items-center gap-2 text-sm">
            <span className="text-muted-foreground">当前区块：</span>
            {hosts && hosts.entries.length > 0 ? <Badge variant="secondary">{hosts.entries.length} 条</Badge> : <span className="text-muted-foreground">为空</span>}
            {hosts?.hasLegacyBlock && <Badge variant="outline" className="border-amber-500/40 text-amber-700 dark:text-amber-300">含 dnspick 旧区块</Badge>}
          </div>
          <Textarea
            readOnly
            value={hosts?.block || "（没有 ghdns 区块）"}
            aria-label="ghdns 区块预览"
            className="min-h-48 resize-y bg-muted/40 font-mono text-xs"
          />
          <p className="text-xs text-muted-foreground">
            写入时会先移除旧的 ghdns 区块与 dnspick 区块，再追加新区块；文件其余内容原样保留。写入后自动执行 <code>ipconfig /flushdns</code>。
          </p>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2">
            <History aria-hidden="true" className="size-4" />
            历史记录
          </CardTitle>
          <CardDescription>每次写入或清除都会记录一条，可把当时的条目重新写回 hosts。</CardDescription>
        </CardHeader>
        <CardContent>
          <div className="overflow-hidden rounded-lg border">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>时间</TableHead>
                  <TableHead className="w-20">操作</TableHead>
                  <TableHead>条目</TableHead>
                  <TableHead className="w-20" />
                </TableRow>
              </TableHeader>
              <TableBody>
                {history.length === 0 && (
                  <TableRow>
                    <TableCell colSpan={4} className="h-16 text-center text-muted-foreground">
                      还没有记录
                    </TableCell>
                  </TableRow>
                )}
                {[...history].reverse().map((h) => (
                  <TableRow key={h.id}>
                    <TableCell className="text-xs">{formatDateTime(h.at)}</TableCell>
                    <TableCell>
                      <Badge variant={h.action === "write" ? "secondary" : "outline"}>{h.action === "write" ? "写入" : "清除"}</Badge>
                    </TableCell>
                    <TableCell className="max-w-md truncate font-mono text-xs text-muted-foreground" title={h.entries.map((e) => `${e.ip} ${e.domain}`).join("\n")}>
                      {h.entries.map((e) => e.domain).join("、") || "—"}
                    </TableCell>
                    <TableCell className="text-right">
                      {h.action === "write" && (
                        <Button size="xs" variant="ghost" disabled={busy} onClick={() => void run(() => api.restoreHistory(h.id), "已恢复该记录")}>
                          恢复
                        </Button>
                      )}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </div>
        </CardContent>
      </Card>
    </div>
  )
}
