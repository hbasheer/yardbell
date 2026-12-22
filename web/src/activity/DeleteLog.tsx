import { useState } from 'react'
import { MoreHorizontal, Trash2 } from 'lucide-react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { later } from '@/components/ui/menu-items'
import { cn } from '@/lib/class-names'
import { confirmAction } from '@/lib/confirm'
import { api } from '@/pipelines/model'
import { inputClass } from '@/settings/ui'
import { deletedText, monthName, unreadBefore, unreadText, type Deleted, type Months } from './model'
import { useLogMonths } from './useLogMonths'

const WHOLE = 'Every entry goes, and Shipped and Numbers start again from nothing. One line stays saying you deleted it.'

const withUnread = (body: string, unread: string[]) => (unread.length ? `${body}\n${unreadText(unread)}` : body)

function cannotDelete(months: Months | null, error: string): { old: string | null; whole: string | null } {
  if (error) return { old: error, whole: error }
  // An empty hint still holds the item back: while the months load there is nothing to say yet.
  if (!months) return { old: '', whole: '' }
  if (!months.months.length) return { old: 'The log is empty.', whole: 'The log is empty.' }
  return { old: months.before.length ? null : 'The log only holds this month.', whole: null }
}

function DeleteItem({ label, hint, onSelect }: { label: string; hint: string | null; onSelect: () => void }) {
  return (
    <DropdownMenuItem variant="destructive" disabled={hint !== null} onSelect={() => later(onSelect)} className="items-start">
      <Trash2 className="mt-px" />
      <span className="grid gap-0.5">
        {label}
        {hint && <span className="text-xs text-muted-foreground">{hint}</span>}
      </span>
    </DropdownMenuItem>
  )
}

function DeleteBefore({ months, onClose, onDeleted }: { months: Months; onClose: () => void; onDeleted: () => void }) {
  const [month, setMonth] = useState(months.before[months.before.length - 1])
  const [busy, setBusy] = useState(false)
  const name = monthName(month)
  const remove = async () => {
    setBusy(true)
    try {
      const done = await api<Deleted>('POST', '/api/activity/delete', { before: month })
      toast(deletedText(done.entries))
      onDeleted()
      onClose()
    } catch (e) {
      toast.error((e as Error).message)
      setBusy(false)
    }
  }
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogTitle>Delete the log before {name}?</DialogTitle>
        <DialogDescription className="whitespace-pre-line">
          {withUnread(`Entries from ${name} on are kept. Shipped and Numbers lose what goes.`, unreadBefore(months, month))}
        </DialogDescription>
        <label className="grid gap-1.5 text-[13px] font-medium">
          Delete everything before
          <select value={month} onChange={(e) => setMonth(e.target.value)} className={cn(inputClass, 'w-full max-w-64 font-normal')}>
            {months.before.map((m) => (
              <option key={m} value={m}>
                {monthName(m)}
              </option>
            ))}
          </select>
        </label>
        <DialogFooter>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="destructive" disabled={busy} onClick={remove}>
            Delete
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

export function MoreMenu({ onDeleted }: { onDeleted: () => void }) {
  const { months, error, read } = useLogMonths()
  const [picking, setPicking] = useState<Months | null>(null)
  const deleteWhole = async () => {
    if (!months) return
    const body = withUnread(WHOLE, unreadBefore(months))
    if (!(await confirmAction({ title: 'Delete the whole log?', body, confirm: 'Delete', danger: true }))) return
    try {
      const done = await api<Deleted>('POST', '/api/activity/delete-all')
      toast(deletedText(done.entries))
      onDeleted()
    } catch (e) {
      toast.error((e as Error).message)
    }
  }
  const hints = cannotDelete(months, error)
  return (
    <>
      <DropdownMenu modal={false} onOpenChange={(open) => open && read()}>
        <DropdownMenuTrigger asChild>
          <Button size="icon-sm" variant="ghost" aria-label="More for the log" title="More" className="shrink-0 text-muted-foreground">
            <MoreHorizontal />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-64">
          <DeleteItem label="Delete old entries…" hint={hints.old} onSelect={() => setPicking(months)} />
          <DeleteItem label="Delete the whole log…" hint={hints.whole} onSelect={() => void deleteWhole()} />
        </DropdownMenuContent>
      </DropdownMenu>
      {picking && <DeleteBefore months={picking} onClose={() => setPicking(null)} onDeleted={onDeleted} />}
    </>
  )
}
