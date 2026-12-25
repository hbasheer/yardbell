import { useCallback, useEffect, useState } from 'react'
import { ChevronRight, Copy, Pencil, RotateCcw, Trash2 } from 'lucide-react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog'
import { api, enc } from '@/dashboard/model'
import { pill, TONE } from '@/dashboard/PullMarks'
import { copy } from '@/lib/actions'
import { cn } from '@/lib/class-names'
import { Inline } from '@/lib/markdown'
import { inputClass } from '@/settings/ui'
import { fromWords, listTitle, ordered, workTitle, type DeletedStep, type DeployList, type Step, type Target, type When } from './model'

type Reload = (list?: DeployList) => unknown
type Act = 'tick' | 'keep' | 'drop' | 'undo' | 'delete' | 'restore'
type Save = (step: Step, text: string, when: When | '') => Promise<boolean>

const UNDO_FOR = 8000

function WhenSelect({ value, onChange }: { value: When | ''; onChange: (when: When | '') => void }) {
  return (
    <select aria-label="When" value={value} onChange={(e) => onChange(e.target.value as When | '')} className={cn(inputClass, 'shrink-0')}>
      <option value="">Yardbell picks</option>
      <option value="before">Before the deploy</option>
      <option value="after">After the deploy</option>
    </select>
  )
}

function EditRow({ step, busy, save, onDone }: { step: Step; busy: boolean; save: Save; onDone: () => void }) {
  const [text, setText] = useState(step.text)
  const [when, setWhen] = useState<When | ''>(step.when)
  const submit = async (e: React.FormEvent) => {
    e.preventDefault()
    if (await save(step, text, when)) onDone()
  }
  return (
    <li data-step={step.id} data-step-edit className="flex items-start gap-2">
      <span aria-hidden className="size-3.5 shrink-0" />
      <form
        onSubmit={submit}
        onKeyDown={(e) => {
          if (e.key !== 'Escape') return
          e.preventDefault()
          onDone()
        }}
        className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5"
      >
        <input aria-label="Step" autoFocus value={text} onChange={(e) => setText(e.target.value)} className={cn(inputClass, 'min-w-40 flex-1')} />
        <WhenSelect value={when} onChange={setWhen} />
        <Button type="submit" size="xs" variant="outline" disabled={busy || !text.trim()}>
          Save
        </Button>
        <Button type="button" size="xs" variant="ghost" onClick={onDone}>
          Cancel
        </Button>
      </form>
    </li>
  )
}

function Row({ step, busy, act, save }: { step: Step; busy: boolean; act: (what: Act, step: Step, done?: boolean) => void; save: Save }) {
  const [editing, setEditing] = useState(false)
  const { status } = step
  const tickable = status === 'open' || status === 'done'
  const settled = status === 'done' || status === 'dropped'
  if (editing) return <EditRow step={step} busy={busy} save={save} onDone={() => setEditing(false)} />
  return (
    <li data-step={step.id} className="flex items-start gap-2">
      {tickable ? (
        <input
          type="checkbox"
          aria-label={status === 'done' ? 'Done' : 'Mark as done'}
          checked={status === 'done'}
          disabled={busy}
          onChange={(e) => act('tick', step, e.target.checked)}
          className="mt-[3px] size-3.5 shrink-0 accent-foreground"
        />
      ) : (
        <span aria-hidden className="size-3.5 shrink-0" />
      )}
      <div className="grid min-w-0 flex-1 gap-0.5">
        <p className={cn('[overflow-wrap:anywhere]', settled && 'text-muted-foreground', status === 'dropped' && 'line-through')}>
          {step.when === 'before' && <span className={cn(pill, TONE.warn, 'mr-1.5 align-[1px]')}>Before the deploy</span>}
          {status === 'suggested' && <span className={cn(pill, TONE[''], 'mr-1.5 align-[1px]')}>Suggested</span>}
          <Inline text={step.text} />
          {step.masked && ' (a value was taken out)'}
          {step.unlisted && ' (no longer listed)'}
        </p>
        <small className="text-xs text-muted-foreground">
          {fromWords(step.from)}
          {status === 'dropped' && ' · dropped'}
        </small>
      </div>
      <span className="flex shrink-0 flex-wrap justify-end gap-1">
        {step.command && (
          <Button type="button" size="xs" variant="ghost" title={`Copy ${step.command}`} onClick={() => copy(step.command, 'the command')} className="text-muted-foreground">
            <Copy className="size-3" /> Copy
          </Button>
        )}
        {status === 'suggested' && (
          <Button type="button" size="xs" variant="outline" disabled={busy} title="Keeps it on the list as a step to do" onClick={() => act('keep', step)}>
            Keep
          </Button>
        )}
        {(status === 'open' || status === 'suggested') && (
          <Button type="button" size="xs" variant="ghost" disabled={busy} title="Takes it off the list. You can undo that" onClick={() => act('drop', step)}>
            Drop
          </Button>
        )}
        {status === 'dropped' && (
          <Button type="button" size="xs" variant="ghost" disabled={busy} onClick={() => act('undo', step)}>
            Undo
          </Button>
        )}
        {status !== 'dropped' && (
          <Button type="button" size="icon-xs" variant="ghost" disabled={busy} aria-label="Edit step" title="Edit step" onClick={() => setEditing(true)} className="text-muted-foreground">
            <Pencil />
          </Button>
        )}
        <Button
          type="button"
          size="icon-xs"
          variant="ghost"
          disabled={busy}
          aria-label="Delete step"
          title="Deletes the step. You can undo that"
          onClick={() => act('delete', step)}
          className="text-muted-foreground hover:text-destructive"
        >
          <Trash2 />
        </Button>
      </span>
    </li>
  )
}

export function DeploySteps({ list, reload, shown }: { list: DeployList; reload: Reload; shown?: number }) {
  const { todo, done } = ordered(list.steps)
  const [all, setAll] = useState(false)
  const [doneOpen, setDoneOpen] = useState<boolean | null>(null)
  const [busy, setBusy] = useState(false)
  const opened = doneOpen ?? !todo.length
  const cut = shown && !all ? todo.slice(0, shown) : todo

  const act = async (what: Act, step: Step, ticked?: boolean) => {
    setBusy(true)
    try {
      const got = await api<{ list?: DeployList }>('POST', `/api/deploy-steps/${what}`, what === 'tick' ? { id: step.id, done: ticked } : { id: step.id })
      if (what === 'drop') toast('Dropped', { duration: UNDO_FOR, action: { label: 'Undo', onClick: () => void act('undo', step) } })
      if (what === 'delete') toast('Deleted', { duration: UNDO_FOR, action: { label: 'Undo', onClick: () => void act('restore', step) } })
      await reload(got.list)
    } catch (e) {
      toast.error((e as Error).message)
    }
    setBusy(false)
  }
  const save: Save = async (step, text, when) => {
    setBusy(true)
    try {
      const got = await api<{ list?: DeployList }>('POST', '/api/deploy-steps/edit', { id: step.id, text, ...(when ? { when } : {}) })
      await reload(got.list)
      return true
    } catch (e) {
      toast.error((e as Error).message)
      return false
    } finally {
      setBusy(false)
    }
  }
  const row = (step: Step) => <Row key={step.id} step={step} busy={busy} act={act} save={save} />

  return (
    <div data-deploy-steps className="grid gap-2 text-[13px] leading-relaxed">
      {cut.length > 0 && <ul className="grid gap-2">{cut.map(row)}</ul>}
      {cut.length < todo.length && (
        <button type="button" data-more onClick={() => setAll(true)} className="justify-self-start text-xs font-medium text-muted-foreground underline-offset-2 hover:text-foreground hover:underline">
          and {todo.length - cut.length} more
        </button>
      )}
      {done.length > 0 && (
        <>
          <button
            type="button"
            data-done-steps
            aria-expanded={opened}
            onClick={() => setDoneOpen(!opened)}
            className="justify-self-start text-xs font-medium text-muted-foreground underline-offset-2 hover:text-foreground hover:underline"
          >
            Done {done.length}
          </button>
          {opened && <ul className="grid gap-2">{done.map(row)}</ul>}
        </>
      )}
    </div>
  )
}

export function AddStep({ target, onAdded }: { target: Target; onAdded: (list: DeployList) => unknown }) {
  const [text, setText] = useState('')
  const [when, setWhen] = useState<When | ''>('')
  const [busy, setBusy] = useState(false)
  const add = async (e: React.FormEvent) => {
    e.preventDefault()
    setBusy(true)
    try {
      const got = await api<{ list: DeployList }>('POST', '/api/deploy-steps/add', { ...target, text, ...(when ? { when } : {}) })
      setText('')
      await onAdded(got.list)
    } catch (err) {
      toast.error((err as Error).message)
    }
    setBusy(false)
  }
  return (
    <form onSubmit={add} className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
      <input aria-label="Step" placeholder="Run a task, add an ENV key, turn on a flag" value={text} onChange={(e) => setText(e.target.value)} className={cn(inputClass, 'min-w-40 flex-1')} />
      <WhenSelect value={when} onChange={setWhen} />
      <Button type="submit" size="sm" variant="outline" disabled={busy || !text.trim()}>
        Add a step
      </Button>
    </form>
  )
}

export function DeletedSteps({ steps, onRestored }: { steps: DeletedStep[]; onRestored: () => unknown }) {
  const [open, setOpen] = useState(false)
  const [busy, setBusy] = useState(false)
  if (!steps.length) return null
  const restore = async (step: DeletedStep) => {
    setBusy(true)
    try {
      await api('POST', '/api/deploy-steps/restore', { id: step.id })
      await onRestored()
    } catch (e) {
      toast.error((e as Error).message)
    }
    setBusy(false)
  }
  return (
    <section aria-label="Deleted in the last day" className="grid gap-2">
      <button
        type="button"
        data-deleted-steps
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className="flex items-center gap-1 justify-self-start px-1 text-xs font-medium text-muted-foreground hover:text-foreground"
      >
        <ChevronRight className={cn('size-3.5 transition-transform', open && 'rotate-90')} /> Deleted in the last day
        <span className="tabular-nums">{steps.length}</span>
      </button>
      {open && (
        <ul className="grid gap-2 px-1 text-[13px] leading-relaxed">
          {steps.map((step) => (
            <li key={step.id} data-deleted-step={step.id} className="flex items-start gap-2">
              <div className="grid min-w-0 flex-1 gap-0.5">
                <p className="text-muted-foreground [overflow-wrap:anywhere]">
                  <Inline text={step.text} />
                </p>
                <small className="text-xs text-muted-foreground">{workTitle(step.work)}</small>
              </div>
              <Button type="button" size="xs" variant="ghost" disabled={busy} title="Puts the step back on its list" onClick={() => void restore(step)} className="shrink-0">
                <RotateCcw className="size-3" /> Restore
              </Button>
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

export type Opened = { list?: string; machine?: string; name?: string }

export function DeployStepsDialog({ of, onClose }: { of: Opened | null; onClose: () => void }) {
  const [list, setList] = useState<DeployList | null>(null)
  const [error, setError] = useState('')
  const read = useCallback(async (id: string) => {
    try {
      setList(await api<DeployList>('GET', `/api/deploy-steps/${enc(id)}`))
      setError('')
    } catch (e) {
      setError((e as Error).message)
    }
  }, [])
  const [id, machine, name] = [of?.list, of?.machine, of?.name]
  useEffect(() => {
    setList(null)
    setError('')
    if (id) void read(id)
  }, [id, machine, name, read])

  const target: Target | null = list ? { list: list.id } : machine && name ? { machine, name } : null
  return (
    <Dialog open={of !== null} onOpenChange={(o) => !o && onClose()}>
      {of && (
        <DialogContent
          aria-describedby={undefined}
          onEscapeKeyDown={(e) => (e.target as Element | null)?.closest?.('[data-step-edit]') && e.preventDefault()}
          className="max-h-[85dvh] overflow-y-auto sm:max-w-xl"
        >
          <div className="grid gap-0.5">
            <DialogTitle>Deploy steps</DialogTitle>
            {list && (
              <p className="text-xs text-muted-foreground">
                {listTitle(list)} · {list.stage_label}
              </p>
            )}
          </div>
          {error && (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          )}
          {list ? (
            <DeploySteps list={list} reload={(fresh) => (fresh ? setList(fresh) : read(list.id))} />
          ) : (
            !of.list && <p className="text-sm text-muted-foreground">No deploy steps yet.</p>
          )}
          {of.list && !list && !error && <p className="text-sm text-muted-foreground">Reading the steps…</p>}
          {target && <AddStep target={target} onAdded={(added) => added && setList(added)} />}
        </DialogContent>
      )}
    </Dialog>
  )
}

export function DeployLine({ list, text }: { list: string; text: string | null }) {
  const [open, setOpen] = useState(false)
  if (!text) return null
  return (
    <>
      <button
        type="button"
        data-deploy-line
        onClick={() => setOpen(true)}
        className="justify-self-start text-left text-xs font-medium text-muted-foreground underline-offset-2 hover:text-foreground hover:underline"
      >
        {text}
      </button>
      <DeployStepsDialog of={open ? { list } : null} onClose={() => setOpen(false)} />
    </>
  )
}
