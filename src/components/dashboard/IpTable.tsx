import { ArrowDown, ArrowUp, ArrowUpDown } from "lucide-react"
import { useMemo, useState } from "react"
import { ColumnDef, createSortedRowModel, rowSortingFeature, sortFns, tableFeatures, useTable } from "@tanstack/react-table"

import { LatencyBadge } from "@/components/dashboard/LatencyBadge"
import { Label } from "@/components/ui/label"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import type { IpRow, RoundReport } from "@/lib/types"
import { buildIpRows } from "@/lib/rows"
import { cn } from "@/lib/utils"

interface Props {
  report: RoundReport
}

// TanStack Table v9：先声明用到的特性，再由 useTable 基于特性生成列类型
const features = tableFeatures({
  rowSortingFeature,
  sortedRowModel: createSortedRowModel(),
  sortFns,
})

const columns: ColumnDef<typeof features, IpRow>[] = [
  {
    id: "domain",
    header: "域名",
    accessorKey: "domain",
    enableSorting: false,
    cell: ({ row }) => (
      <span className={cn("font-mono text-xs", row.original.isBest && "font-semibold text-primary")}>{row.original.domain}</span>
    ),
  },
  {
    id: "ip",
    header: "IP",
    accessorKey: "ip",
    cell: ({ row }) => (
      <code className={cn("font-mono text-xs select-all", row.original.isBest && "font-semibold text-primary")}>
        {row.original.ip}
        {row.original.isBest && <span className="sr-only">（最优）</span>}
      </code>
    ),
  },
  {
    id: "port",
    header: "端口",
    accessorKey: "port",
    cell: ({ row }) => <span className="font-mono text-xs">{row.original.port}</span>,
  },
  {
    id: "latency",
    header: "延迟",
    accessorFn: (r) => r.latencyMs ?? Number.POSITIVE_INFINITY,
    cell: ({ row }) => <LatencyBadge ms={row.original.latencyMs} />,
  },
  {
    id: "status",
    header: "状态",
    accessorFn: (r) => (r.ok ? "可达" : "不可达"),
    enableSorting: false,
    cell: ({ row }) => (
      <span className={cn("text-xs", row.original.ok ? "text-emerald-600 dark:text-emerald-400" : "text-muted-foreground")}>
        {row.original.ok ? "可达" : "不可达"}
      </span>
    ),
  },
  {
    id: "source",
    header: "来源 DNS",
    accessorKey: "source",
    enableSorting: false,
    cell: ({ row }) => (
      <span className="block max-w-56 truncate text-xs text-muted-foreground" title={row.original.source}>
        {row.original.source}
      </span>
    ),
  },
]

/** IP 明细表：域名 × IP × 端口，支持按域名 / 端口 / 仅可达筛选与延迟排序。 */
export function IpTable({ report }: Props) {
  const data = useMemo(() => buildIpRows(report), [report])
  const domains = useMemo(() => ["all", ...report.domains.map((d) => d.domain)], [report])
  const ports = useMemo(() => ["all", ...Array.from(new Set(report.ports.map((p) => p.port))).sort((a, b) => a - b).map(String)], [report])

  const [domain, setDomain] = useState("all")
  const [port, setPort] = useState("all")
  const [reachableOnly, setReachableOnly] = useState(false)

  const filtered = useMemo(
    () =>
      data.filter((r) => (domain === "all" || r.domain === domain) && (port === "all" || String(r.port) === port) && (!reachableOnly || r.ok)),
    [data, domain, port, reachableOnly],
  )

  const table = useTable({
    features,
    columns,
    data: filtered,
    initialState: { sorting: [{ id: "latency", desc: false }] },
  })

  const rows = table.getRowModel().rows
  const reachableCount = filtered.filter((r) => r.ok).length

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-3">
        <div className="flex items-center gap-2">
          <Label htmlFor="filter-domain" className="text-xs text-muted-foreground">
            域名
          </Label>
          <Select value={domain} onValueChange={setDomain}>
            <SelectTrigger id="filter-domain" size="sm" className="w-64">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {domains.map((d) => (
                <SelectItem key={d} value={d}>
                  {d === "all" ? "全部域名" : d}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
        <div className="flex items-center gap-2">
          <Label htmlFor="filter-port" className="text-xs text-muted-foreground">
            端口
          </Label>
          <Select value={port} onValueChange={setPort}>
            <SelectTrigger id="filter-port" size="sm" className="w-28">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {ports.map((p) => (
                <SelectItem key={p} value={p}>
                  {p === "all" ? "全部端口" : `:${p}`}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
        <Label className="flex items-center gap-2 text-xs text-muted-foreground">
          <Switch checked={reachableOnly} onCheckedChange={setReachableOnly} aria-label="仅显示可达" />
          仅显示可达
        </Label>
        <span className="ml-auto text-xs text-muted-foreground">
          {filtered.length} 行 · 可达 {reachableCount}
        </span>
      </div>

      <div className="overflow-hidden rounded-lg border">
        <Table>
          <TableHeader>
            {table.getHeaderGroups().map((hg) => (
              <TableRow key={hg.id}>
                {hg.headers.map((h) => {
                  const sorted = h.column.getIsSorted()
                  return (
                    <TableHead key={h.id} aria-sort={sorted === "asc" ? "ascending" : sorted === "desc" ? "descending" : "none"}>
                      {h.isPlaceholder ? null : h.column.getCanSort() ? (
                        <button
                          type="button"
                          onClick={h.column.getToggleSortingHandler()}
                          className="-ml-2 inline-flex items-center gap-1 rounded px-2 py-0.5 font-medium hover:text-foreground focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
                        >
                          <table.FlexRender header={h} />
                          {sorted === "asc" ? (
                            <ArrowUp aria-hidden="true" className="size-3" />
                          ) : sorted === "desc" ? (
                            <ArrowDown aria-hidden="true" className="size-3" />
                          ) : (
                            <ArrowUpDown aria-hidden="true" className="size-3 opacity-50" />
                          )}
                        </button>
                      ) : (
                        <table.FlexRender header={h} />
                      )}
                    </TableHead>
                  )
                })}
              </TableRow>
            ))}
          </TableHeader>
          <TableBody>
            {rows.length === 0 ? (
              <TableRow>
                <TableCell colSpan={columns.length} className="h-20 text-center text-muted-foreground">
                  没有符合条件的记录
                </TableCell>
              </TableRow>
            ) : (
              rows.map((row) => (
                <TableRow key={row.id} data-state={row.original.isBest ? "selected" : undefined}>
                  {row.getAllCells().map((cell) => (
                    <TableCell key={cell.id}>
                      <table.FlexRender cell={cell} />
                    </TableCell>
                  ))}
                </TableRow>
              ))
            )}
          </TableBody>
        </Table>
      </div>
    </div>
  )
}
