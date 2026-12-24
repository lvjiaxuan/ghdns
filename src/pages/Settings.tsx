import { RotateCcw, Save } from "lucide-react"
import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import { api, toErrorMessage } from "@/lib/tauri"
import type { Settings, Theme } from "@/lib/types"
import { useAppStore } from "@/stores/app"

const THEME_LABEL: Record<Theme, string> = { dark: "深色", light: "浅色", system: "跟随系统" }

function NumberField({ label, hint, value, onChange, min, max, step = 1 }: { label: string; hint?: string; value: number; onChange: (v: number) => void; min: number; max: number; step?: number }) {
  return (
    <div className="flex flex-col gap-1.5">
      <Label htmlFor={`setting-${label}`}>{label}</Label>
      <Input
        id={`setting-${label}`}
        type="number"
        inputMode="numeric"
        min={min}
        max={max}
        step={step}
        value={Number.isFinite(value) ? value : ""}
        onChange={(e) => onChange(Number(e.target.value))}
        className="w-32"
      />
      {hint && <span className="text-xs text-muted-foreground">{hint}</span>}
    </div>
  )
}

function ToggleRow({ label, hint, checked, onChange }: { label: string; hint: string; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <div className="flex items-start justify-between gap-6 py-3 first:pt-0 last:pb-0">
      <div className="flex flex-col gap-0.5">
        <span className="text-sm font-medium">{label}</span>
        <span className="text-xs text-muted-foreground">{hint}</span>
      </div>
      <Switch checked={checked} onCheckedChange={onChange} aria-label={label} />
    </div>
  )
}

/** 设置页：轮询、端口、查询参数、自动化、窗口与主题。保存后立即生效。 */
export function Settings() {
  const settings = useAppStore((s) => s.settings)
  const saveSettings = useAppStore((s) => s.saveSettings)
  const resetConfig = useAppStore((s) => s.resetConfig)
  const notify = useAppStore((s) => s.notify)
  const [draft, setDraft] = useState<Settings>(settings)
  const [portsText, setPortsText] = useState(settings.ports.join(", "))
  const [saving, setSaving] = useState(false)

  // 外部（如主题切换）更新设置时同步草稿
  useEffect(() => {
    setDraft(settings)
    setPortsText(settings.ports.join(", "))
  }, [settings])

  const set = <K extends keyof Settings>(key: K, value: Settings[K]) => setDraft((d) => ({ ...d, [key]: value }))

  const dirty = JSON.stringify(draft) !== JSON.stringify(settings) || portsText !== settings.ports.join(", ")

  const save = async () => {
    const ports = Array.from(
      new Set(
        portsText
          .split(/[,，\s]+/)
          .map((p) => p.trim())
          .filter(Boolean)
          .map(Number)
          .filter((n) => Number.isInteger(n) && n > 0 && n <= 65535),
      ),
    )
    if (ports.length === 0) {
      notify("端口至少填写一个（1–65535）")
      return
    }
    setSaving(true)
    try {
      await saveSettings({ ...draft, ports })
      setPortsText(ports.join(", "))
      notify("设置已保存")
    } catch (e) {
      notify(toErrorMessage(e))
    } finally {
      setSaving(false)
    }
  }

  return (
    <div className="flex max-w-3xl flex-col gap-4">
      <Card>
        <CardHeader>
          <CardTitle>轮询</CardTitle>
          <CardDescription>由后台定时执行，窗口隐藏到托盘后仍会按时运行。</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <NumberField label="轮询间隔（分钟）" hint="1–1440；一轮结束后开始计时" value={draft.pollIntervalMin} min={1} max={1440} onChange={(v) => set("pollIntervalMin", v)} />
          <ToggleRow label="自动写入 hosts" hint="每轮结束后，若最优 IP 集合有变化则自动写入并刷新 DNS 缓存" checked={draft.autoWriteHosts} onChange={(v) => set("autoWriteHosts", v)} />
          <ToggleRow label="最优 IP 变化时通知" hint="弹出 Windows 通知；提权进程若不显示通知，托盘提示文字仍会更新" checked={draft.notifyOnChange} onChange={(v) => set("notifyOnChange", v)} />
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>测试参数</CardTitle>
          <CardDescription>下一轮测试生效。连续 5 次查询失败的服务器会被判定为不可达。</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="setting-ports">端口</Label>
            <Input id="setting-ports" value={portsText} onChange={(e) => setPortsText(e.target.value)} placeholder="443, 22" className="w-48 font-mono" />
            <span className="text-xs text-muted-foreground">用逗号或空格分隔，对每个 IP 做一次 TCP 连接测试</span>
          </div>
          <NumberField label="每域名查询次数" hint="1–10；首次预热不计分" value={draft.queriesPerDomain} min={1} max={10} onChange={(v) => set("queriesPerDomain", v)} />
          <NumberField label="超时（毫秒）" hint="200–30000；单次查询与端口连接的超时" value={draft.timeoutMs} min={200} max={30000} step={100} onChange={(v) => set("timeoutMs", v)} />
          <NumberField label="并发" hint="1–128；同时进行的 DNS 服务器任务数与端口连接数" value={draft.concurrency} min={1} max={128} onChange={(v) => set("concurrency", v)} />
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>服务器与窗口</CardTitle>
        </CardHeader>
        <CardContent className="flex flex-col gap-2">
          <ToggleRow label="包含系统 DNS" hint="把当前系统使用的 DNS 服务器加入测试，名称为“系统 DNS n”" checked={draft.includeSystemDns} onChange={(v) => set("includeSystemDns", v)} />
          <ToggleRow label="关闭窗口时最小化到托盘" hint="关闭后应用继续在托盘运行；关闭此项则直接退出" checked={draft.closeToTray} onChange={(v) => set("closeToTray", v)} />
          <div className="flex items-center justify-between gap-6 py-3">
            <div className="flex flex-col gap-0.5">
              <span className="text-sm font-medium">主题</span>
              <span className="text-xs text-muted-foreground">深色为主，可切换浅色或跟随系统</span>
            </div>
            <Select value={draft.theme} onValueChange={(v) => set("theme", v as Theme)}>
              <SelectTrigger className="w-36" aria-label="主题">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {(["dark", "light", "system"] as Theme[]).map((t) => (
                  <SelectItem key={t} value={t}>
                    {THEME_LABEL[t]}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>配置文件</CardTitle>
          <CardDescription>config.toml 保存 DNS 服务器与域名，settings.toml 保存以上设置，history.jsonl 保存 hosts 写入历史。</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-wrap gap-2">
          <Button variant="outline" onClick={() => api.openConfigDir().catch((e) => notify(toErrorMessage(e)))}>
            打开配置目录
          </Button>
          <Button
            variant="destructive"
            onClick={() => {
              if (window.confirm("恢复默认配置会覆盖 config.toml 中的 DNS 服务器与域名（设置不受影响），确定吗？")) {
                resetConfig().catch((e) => notify(toErrorMessage(e)))
              }
            }}
          >
            <RotateCcw aria-hidden="true" />
            恢复默认配置
          </Button>
        </CardContent>
      </Card>

      <div className="sticky bottom-0 flex justify-end border-t bg-background/90 py-3 backdrop-blur">
        <Button disabled={!dirty || saving} onClick={() => void save()}>
          <Save aria-hidden="true" />
          {saving ? "保存中…" : "保存设置"}
        </Button>
      </div>
    </div>
  )
}

