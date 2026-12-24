import { Plus, Trash2 } from "lucide-react"
import { useState } from "react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { api, toErrorMessage } from "@/lib/tauri"
import type { Domain } from "@/lib/types"
import { useAppStore } from "@/stores/app"
import { useRoundStore } from "@/stores/round"

/** 域名页：分类 chip、启用开关、增删。 */
export function Domains() {
  const config = useAppStore((s) => s.config)
  const saveConfig = useAppStore((s) => s.saveConfig)
  const notify = useAppStore((s) => s.notify)
  const report = useRoundStore((s) => s.report)
  const [name, setName] = useState("")
  const [category, setCategory] = useState("github")
  const [saving, setSaving] = useState(false)

  const bestOf = (domain: string) => report?.best.find((b) => b.domain === domain)

  const update = async (domains: Domain[]) => {
    setSaving(true)
    try {
      await saveConfig({ ...config, domains })
    } catch (e) {
      notify(toErrorMessage(e))
    } finally {
      setSaving(false)
    }
  }

  const add = () => {
    const clean = name.trim().toLowerCase().replace(/\.$/, "")
    if (!clean || !/^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+$/.test(clean)) {
      notify("请输入合法域名，如 github.com")
      return
    }
    if (config.domains.some((d) => d.name === clean)) {
      notify("该域名已存在")
      return
    }
    const cat = category.trim() || "custom"
    void update([...config.domains, { name: clean, category: cat, enabled: true }]).then(() => {
      setName("")
    })
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>域名</CardTitle>
        <CardDescription>每轮对每个域名查询 A 记录，汇总所有 DNS 服务器返回的 IP 后测试端口延迟。配置保存在 config.toml。</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <form
          className="flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault()
            add()
          }}
        >
          <div className="flex w-72 flex-col gap-1">
            <span className="text-xs text-muted-foreground">域名</span>
            <Input value={name} onChange={(e) => setName(e.target.value)} placeholder="github.com" className="font-mono" />
          </div>
          <div className="flex w-40 flex-col gap-1">
            <span className="text-xs text-muted-foreground">分类</span>
            <Input value={category} onChange={(e) => setCategory(e.target.value)} placeholder="github" />
          </div>
          <Button type="submit" disabled={saving}>
            <Plus aria-hidden="true" />
            添加
          </Button>
        </form>

        <div className="overflow-hidden rounded-lg border">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead className="w-14">启用</TableHead>
                <TableHead>域名</TableHead>
                <TableHead className="w-28">分类</TableHead>
                <TableHead>当前最优 IP</TableHead>
                <TableHead className="w-12" />
              </TableRow>
            </TableHeader>
            <TableBody>
              {config.domains.length === 0 && (
                <TableRow>
                  <TableCell colSpan={5} className="h-16 text-center text-muted-foreground">
                    还没有配置域名
                  </TableCell>
                </TableRow>
              )}
              {config.domains.map((d) => {
                const best = bestOf(d.name)
                return (
                  <TableRow key={d.name}>
                    <TableCell>
                      <Switch
                        checked={d.enabled}
                        onCheckedChange={(v) => void update(config.domains.map((x) => (x === d ? { ...x, enabled: v } : x)))}
                        aria-label={`启用 ${d.name}`}
                      />
                    </TableCell>
                    <TableCell className="font-mono text-xs">{d.name}</TableCell>
                    <TableCell>
                      <Badge variant="secondary" className="font-mono text-[11px]">
                        {d.category || "custom"}
                      </Badge>
                    </TableCell>
                    <TableCell className="font-mono text-xs text-muted-foreground">{best ? best.ip : "—"}</TableCell>
                    <TableCell className="text-right">
                      <Button size="icon-xs" variant="ghost" aria-label={`删除 ${d.name}`} onClick={() => void update(config.domains.filter((x) => x !== d))}>
                        <Trash2 aria-hidden="true" />
                      </Button>
                    </TableCell>
                  </TableRow>
                )
              })}
            </TableBody>
          </Table>
        </div>

        <p className="text-xs text-muted-foreground">
          配置目录：<button type="button" className="underline underline-offset-2 hover:text-foreground" onClick={() => api.openConfigDir().catch((e) => notify(toErrorMessage(e)))}>在资源管理器中打开</button>
        </p>
      </CardContent>
    </Card>
  )
}
