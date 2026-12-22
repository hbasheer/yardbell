import { useEffect, useRef, useState } from 'react'
import { toast } from 'sonner'
import { deletedText, monthName } from '@/activity/model'
import { cn } from '@/lib/class-names'
import { confirmAction } from '@/lib/confirm'
import { api } from '@/pipelines/model'
import { setSavedNote } from './saved'
import { Group, Row, Segmented } from './ui'

const KEEP = '/api/settings/activity-log/keep'
const KEPT_FOR: [string, string][] = [
  ['forever', 'Forever'],
  ['12', '12 months'],
  ['6', '6 months'],
  ['3', '3 months']
]

type Held = { keep_months: number | null; months: number; first: string | null; bytes: number }
type Kept = { saved: true; deleted: number } | { saved: false; keep: string; entries: number }

const KB = 1024
const MB = KB * 1024
const GB = MB * 1024

function size(bytes: number): string {
  if (bytes >= GB) return `${(bytes / GB).toFixed(1)} GB`
  if (bytes >= MB) return `${Math.round(bytes / MB)} MB`
  return `${Math.ceil(bytes / KB)} KB`
}

function heldText(held: Held): string {
  if (!held.months || !held.first) return 'The log is empty.'
  const months = held.months === 1 ? '1 month' : `${held.months} months`
  return `The log holds ${months}, from ${monthName(held.first)}, ${size(held.bytes)}.`
}

export function KeepTheLog() {
  const [held, setHeld] = useState<Held | null>(null)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const asked = useRef(0)
  const read = () => {
    const n = ++asked.current
    api<Held>('GET', KEEP).then(
      (got) => {
        if (n !== asked.current) return
        setHeld(got)
        setError('')
      },
      (e: Error) => n === asked.current && setError(e.message)
    )
  }
  useEffect(read, [])
  const choose = async (value: string) => {
    if (busy) return
    const keep_months = value === 'forever' ? null : Number(value)
    setBusy(true)
    try {
      let done = await api<Kept>('POST', KEEP, { keep_months })
      while (!done.saved) {
        const sure = await confirmAction({
          title: `Keep the log for ${keep_months} months?`,
          body: `Entries before ${monthName(done.keep)} are deleted now, and Shipped and Numbers lose them.`,
          confirm: 'Delete and save',
          danger: true
        })
        if (!sure) return
        done = await api<Kept>('POST', KEEP, { keep_months, keep: done.keep })
      }
      toast(done.deleted ? `Saved. ${deletedText(done.deleted)}` : 'Saved')
      setSavedNote(null)
    } catch (e) {
      toast.error((e as Error).message)
    } finally {
      setBusy(false)
      read()
    }
  }
  if (!held && !error) return null
  return (
    <Group>
      <p data-log-holds role={error ? 'alert' : undefined} className={cn('py-3 text-[13px]', error && 'text-destructive')}>
        {error || (held && heldText(held))}
      </p>
      {held && (
        <Row
          label="Keep the log for"
          description="Older months are deleted by themselves, a whole month at a time, once all of it is older than this."
          control={
            <Segmented label="Keep the log for" value={held.keep_months === null ? 'forever' : String(held.keep_months)} onChange={choose} options={KEPT_FOR} />
          }
        />
      )}
    </Group>
  )
}
