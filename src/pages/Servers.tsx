import { Plus, Trash2 } from "lucide-react"
import { useEffect, useState } from "react"

import { LatencyBadge } from "@/components/dashboard/LatencyBadge"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { toErrorMessage } from "@/lib/tauri"
import type { DnsServer, Protocol, ServerReport } from "@/lib/types"
import { useAppStore } from "@/stores/app"
import { useRoundStore } from "@/stores/round"
import { cn } from "@/lib/utils"

const PROTOCOLS: Protocol[] = ["udp", "dot", "doh", "doh3"]
const PROTOCOL_LABEL: Record<Protocol, string> = { udp: "UDP", dot: "DoT", doh: "DoH", doh3: "DoH3" }

function protocolBadge(protocol: Protocol) {
  const cls: Record<Protocol, string> = {
    udp: "bg-sky-500/12 text-sky-700 dark:text-sky-300",
    dot: "bg-violet-500/12 text-violet-700 dark:text-violet-300",
    doh: "bg-teal-500/12 text-teal-700 dark:text-teal-300",
    doh3: "bg-amber-500/12 text-amber-700 dark:text-amber-300",
  }
  return (
    <Badge variant="outline" className={cn("font-mono text-[11px]", cls[protocol])}>
      {PROTOCOL_LABEL[protocol]}
    </Badge>
  )
}

function ServerDialog({ server, onClose }: { server: DnsServer | null; onClose: () => void }) {
  const saveConfig = useAppStore((s) => s.saveConfig)
  const config = useAppStore((s) => s.config)
  const notify = useAppStore((s) => s.notify)
  const [open, setOpen] = useState(true)
  const [name, setName] = useState(server?.name ?? "")
  const [address, setAddress] = useState(server?.address ?? "")
  const [protocol, setProtocol] = useState<Protocol>(server?.protocol ?? "udp")
  const [saving, setSaving] = useState(false)

  useEffect(() => {
    if (!open) onClose()
  }, [open, onClose])

  const submit = async () => {
    if (!name.trim() || !address.trim()) {
      notify("名称和地址不能为空")
      return
    }
    setSaving(true)
    try {
      const next: DnsServer = { name: name.trim(), address: address.trim(), protocol, enabled: server?.enabled ?? true, isSystem: false }
      const servers = server
        ? config.servers.map((s) => (s === server ? next : s))
        : [...config.servers, next]
      await saveConfig({ ...config, servers })
      setOpen(false)
    } catch (e) {
      notify(toErrorMessage(e))
    } finally {
      setSaving(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{server ? "编辑 DNS 服务器" : "添加 DNS 服务器"}</DialogTitle>
          <DialogDescription>地址格式随协议变化，保存后下一轮测试生效。</DialogDescription>
        </DialogHeader>
        <form
          className="flex flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault()
            void submit()
          }}
        >
          <div className="flex flex-col gap-2">
            <Label htmlFor="server-name">名称</Label>
            <Input id="server-name" value={name} onChange={(e) => setName(e.target.value)} placeholder="如 东京" required />
          </div>
          <div className="flex flex-col gap-2">
            <Label htmlFor="server-protocol">协议</Label>
            <Select value={protocol} onValueChange={(v) => setProtocol(v as Protocol)}>
              <SelectTrigger id="server-protocol">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {PROTOCOLS.map((p) => (
                  <SelectItem key={p} value={p}>
                    {PROTOCOL_LABEL[p]}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <div className="flex flex-col gap-2">
            <Label htmlFor="server-address">地址</Label>
            <Input id="server-address" value={address} onChange={(e) => setAddress(e.target.value)} placeholder="8.8.8.8" className="font-mono" required />
            <p className="text-xs text-muted-foreground">{protocolAddressHint(protocol)}</p>
          </div>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => setOpen(false)}>
              取消
            </Button>
            <Button type="submit" disabled={saving}>
              保存
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

function protocolAddressHint(protocol: Protocol): string {
  switch (protocol) {
    case "udp":
      return "IP 或主机名，可带端口，如 8.8.8.8 / dns.alidns.com:53"
    case "dot":
      return "主机名，可带端口，如 dns.google:853"
    case "doh":
      return "完整 URL，如 https://dns.alidns.com/dns-query"
    case "doh3":
      return "完整 URL，如 h3://dns.alidns.com/dns-query"
  }
}

function statsFor(reports: ServerReport[] | undefined, server: DnsServer) {
  return reports?.find((r) => r.address.trim() === server.address.trim() && r.protocol === server.protocol)
}

/** DNS 服务器页：配置中的服务器（可编辑）+ 系统 DNS（只读），并显示最近一轮表现。 */
export function Servers() {
  const config = useAppStore((s) => s.config)
  const saveConfig = useAppStore((s) => s.saveConfig)
  const systemServers = useAppStore((s) => s.systemServers)
  const includeSystemDns = useAppStore((s) => s.settings.includeSystemDns)
  const settings = useAppStore((s) => s.settings)
  const notify = useAppStore((s) => s.notify)
  const reports = useRoundStore((s) => s.report?.servers)
  const [editing, setEditing] = useState<DnsServer | "new" | null>(null)

  const toggleEnabled = async (server: DnsServer, enabled: boolean) => {
    try {
      await saveConfig({ ...config, servers: config.servers.map((s) => (s === server ? { ...s, enabled } : s)) })
    } catch (e) {
      notify(toErrorMessage(e))
    }
  }

  const remove = async (server: DnsServer) => {
    try {
      await saveConfig({ ...config, servers: config.servers.filter((s) => s !== server) })
    } catch (e) {
      notify(toErrorMessage(e))
    }
  }

  const toggleSystemDns = async (include: boolean) => {
    try {
      await useAppStore.getState().saveSettings({ ...settings, includeSystemDns: include })
    } catch (e) {
      notify(toErrorMessage(e))
    }
  }

  const renderRow = (server: DnsServer, editable: boolean) => {
    const stats = statsFor(reports, server)
    return (
      <TableRow key={`${server.protocol}|${server.address}`}>
        <TableCell>
          {editable ? (
            <Switch checked={server.enabled} onCheckedChange={(v) => void toggleEnabled(server, v)} aria-label={`启用 ${server.name}`} />
          ) : (
            <span className="text-xs text-muted-foreground">{includeSystemDns ? "参与" : "不参与"}</span>
          )}
        </TableCell>
        <TableCell className="font-medium">{server.name}</TableCell>
        <TableCell className="font-mono text-xs">{server.address}</TableCell>
        <TableCell>{protocolBadge(server.protocol)}</TableCell>
        <TableCell>{server.isSystem ? <Badge variant="secondary">系统</Badge> : <span className="text-xs text-muted-foreground">—</span>}</TableCell>
        <TableCell>
          {stats ? (
            <span className="font-mono text-xs tabular-nums">
              {Math.round(stats.successRate * 100)}% <span className="text-muted-foreground">({stats.success}/{stats.total})</span>
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">—</span>
          )}
        </TableCell>
        <TableCell>{stats ? <LatencyBadge ms={stats.avgLatencyMs} /> : <span className="text-xs text-muted-foreground">—</span>}</TableCell>
        <TableCell className="text-right">
          {editable && (
            <div className="flex justify-end gap-1">
              <Button size="xs" variant="ghost" onClick={() => setEditing(server)}>
                编辑
              </Button>
              <Button size="icon-xs" variant="ghost" aria-label={`删除 ${server.name}`} onClick={() => void remove(server)}>
                <Trash2 aria-hidden="true" />
              </Button>
            </div>
          )}
        </TableCell>
      </TableRow>
    )
  }

  return (
    <div className="flex flex-col gap-4">
      <Card>
        <CardHeader className="flex-row items-start justify-between">
          <div className="flex flex-col gap-1">
            <CardTitle>DNS 服务器</CardTitle>
            <CardDescription>每台服务器在一轮测试中独立并发查询；连续 5 次失败会判定不可达并跳过剩余查询。</CardDescription>
          </div>
          <Button size="sm" onClick={() => setEditing("new")}>
            <Plus aria-hidden="true" />
            添加服务器
          </Button>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <div className="overflow-hidden rounded-lg border">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead className="w-14">启用</TableHead>
                  <TableHead>名称</TableHead>
                  <TableHead>地址</TableHead>
                  <TableHead>协议</TableHead>
                  <TableHead className="w-16">系统</TableHead>
                  <TableHead>最近成功率</TableHead>
                  <TableHead>平均延迟</TableHead>
                  <TableHead className="w-24" />
                </TableRow>
              </TableHeader>
              <TableBody>
                {config.servers.length === 0 && (
                  <TableRow>
                    <TableCell colSpan={8} className="h-16 text-center text-muted-foreground">
                      还没有配置服务器
                    </TableCell>
                  </TableRow>
                )}
                {config.servers.map((s) => renderRow(s, true))}
                {includeSystemDns && systemServers.map((s) => renderRow(s, false))}
              </TableBody>
            </Table>
          </div>

          <Label className="flex items-center gap-3 text-sm font-normal">
            <Switch checked={includeSystemDns} onCheckedChange={(v) => void toggleSystemDns(v)} aria-label="包含系统 DNS" />
            <span>
              把当前系统的 DNS 服务器加入测试（名称“系统 DNS n”，协议 UDP）
              {systemServers.length === 0 && <span className="ml-2 text-xs text-muted-foreground">未检测到系统 DNS</span>}
            </span>
          </Label>
        </CardContent>
      </Card>

      {editing && <ServerDialog server={editing === "new" ? null : editing} onClose={() => setEditing(null)} />}
    </div>
  )
}
