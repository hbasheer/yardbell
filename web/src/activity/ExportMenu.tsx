import { Download } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { exportHref, leftOutText, logFiltered, RANGES, unreadBefore } from './model'
import { useLogMonths } from './useLogMonths'

export function ExportMenu({ params }: { params: URLSearchParams }) {
  const { months, error, read } = useLogMonths()
  const unread = months ? unreadBefore(months) : []
  const notes = [logFiltered(params) ? "Uses the Log's filters." : '', unread.length ? leftOutText(unread) : '', error].filter((note) => note)
  return (
    <DropdownMenu modal={false} onOpenChange={(open) => open && read()}>
      <DropdownMenuTrigger asChild>
        <Button size="sm" variant="outline" aria-label="Export the log" title="Export" className="shrink-0">
          <Download />
          <span className="hidden @md/activity:inline">Export</span>
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-64">
        {RANGES.map(([range, label]) => (
          <DropdownMenuItem key={range} asChild>
            <a href={exportHref(range, params)} download>
              {label}
            </a>
          </DropdownMenuItem>
        ))}
        {notes.length > 0 && (
          <>
            <DropdownMenuSeparator />
            <div className="grid gap-1 px-2.5 py-1 text-xs text-muted-foreground">
              {notes.map((note) => (
                <p key={note}>{note}</p>
              ))}
            </div>
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
