import { useCallback, useEffect, useState } from 'react'
import { toast } from 'sonner'
import { BookMarked, Trash2 } from 'lucide-react'
import { api } from '@/pipelines/model'
import { follow } from '@/dashboard/DashboardPage'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/class-names'
import { scopeKey, type Listed, type Remembered } from './aiAnswers'
import { EmptyState, Pill, Section, areaClass, inputClass } from './ui'

const DESCRIPTION =
  'When you answer the AI on Now, it remembers the answer for that subject and uses it next time instead of asking. Change or delete one here, and it asks you again.'

export function AiAnswersSection() {
  const [listed, setListed] = useState<Listed | null>(null)
  const [error, setError] = useState('')
  const [editing, setEditing] = useState(() => new URLSearchParams(location.search).get('answer') || '')

  const load = useCallback(async () => {
    try {
      setListed(await api<Listed>('GET', '/api/ai/answers'))
      setError('')
    } catch (e) {
      setError((e as Error).message)
    }
  }, [])
  useEffect(() => {
    load()
  }, [load])

  const remove = async (r: Remembered) => {
    try {
      await api('DELETE', `/api/ai/answers/${encodeURIComponent(r.id)}`)
      toast(`Deleted. The AI asks you about ${r.about} again next time.`)
      if (editing === r.id) setEditing('')
      load()
    } catch (e) {
      toast.error((e as Error).message)
    }
  }

  return (
    <Section title="Answers the AI remembers" description={DESCRIPTION}>
      {error && (
        <p role="alert" className="text-sm text-destructive">
          Could not read the remembered answers: {error}
        </p>
      )}
      {listed?.problem && (
        <p role="alert" className="rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-[13px] text-destructive">
          {listed.problem}
        </p>
      )}
      {!listed && !error && <p className="text-sm text-muted-foreground">Reading the remembered answers…</p>}
      {listed && editing && !listed.answers.some((r) => r.id === editing) && (
        <p role="status" className="text-sm text-muted-foreground">
          That answer is no longer remembered. It was changed, undone or deleted since.
        </p>
      )}
      {listed && !listed.answers.length && (
        <div className="rounded-xl border border-dashed border-border">
          <EmptyState icon={BookMarked} title="Nothing remembered yet." />
        </div>
      )}
      {listed && listed.answers.length > 0 && (
        <ul className="grid gap-3">
          {listed.answers.map((r) => (
            <AnswerCard
              key={r.id}
              r={r}
              scopes={listed.scopes}
              editing={editing === r.id}
              onEdit={(on) => setEditing(on ? r.id : '')}
              onSaved={() => {
                setEditing('')
                toast('Saved. The AI uses this answer from now on.')
                load()
              }}
              onDelete={() => remove(r)}
            />
          ))}
        </ul>
      )}
    </Section>
  )
}

type CardProps = {
  r: Remembered
  scopes: Listed['scopes']
  editing: boolean
  onEdit: (on: boolean) => void
  onSaved: () => void
  onDelete: () => void
}

function AnswerCard({ r, scopes, editing, onEdit, onSaved, onDelete }: CardProps) {
  const chat = `/dispatch?c=${encodeURIComponent(r.conversation)}`
  return (
    <li data-answer={r.id} className="rounded-xl border border-border bg-card">
      <header className="flex items-center gap-2 border-b border-border/60 py-2 pr-2 pl-5">
        <h3 className="min-w-0 flex-1 truncate text-[13px] font-semibold" title={r.question}>
          {r.about}
        </h3>
        {r.dismissed && <Pill tone="neutral">Not asked</Pill>}
        <button
          type="button"
          aria-label={`Delete the answer on ${r.about}`}
          title="Delete"
          onClick={onDelete}
          className="grid size-8 shrink-0 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-destructive"
        >
          <Trash2 className="size-4" />
        </button>
      </header>
      <div className="grid gap-1.5 px-5 py-3 text-[13px]">
        {editing ? (
          <Editor r={r} scopes={scopes} onCancel={() => onEdit(false)} onSaved={onSaved} />
        ) : (
          <>
            <p className={cn('whitespace-pre-wrap break-words', r.dismissed && 'text-muted-foreground')}>
              {r.dismissed ? 'You asked not to be asked about this.' : r.answer}
            </p>
            <p className="text-xs text-muted-foreground">For {r.where}</p>
            <p className="text-xs text-muted-foreground">
              Remembered from your answer on {r.day}
              {r.conversation && (
                <>
                  {' · '}
                  <a
                    href={chat}
                    onClick={(ev) => {
                      if (ev.metaKey || ev.ctrlKey || ev.shiftKey) return
                      ev.preventDefault()
                      follow(chat)
                    }}
                    className="font-medium text-foreground underline-offset-2 hover:underline"
                  >
                    Open the conversation
                  </a>
                </>
              )}
              {r.edited && ' · Edited'}
            </p>
            <div className="pt-1">
              <Button size="xs" variant="outline" onClick={() => onEdit(true)}>
                Edit
              </Button>
            </div>
          </>
        )}
      </div>
    </li>
  )
}

function Editor({ r, scopes, onCancel, onSaved }: { r: Remembered; scopes: Listed['scopes']; onCancel: () => void; onSaved: () => void }) {
  const [answer, setAnswer] = useState(r.answer)
  const [where, setWhere] = useState(scopeKey(r.scope))
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const options = scopes.some((s) => scopeKey(s.scope) === scopeKey(r.scope)) ? scopes : [{ scope: r.scope, words: r.where }, ...scopes]
  const save = async () => {
    setBusy(true)
    try {
      await api('PUT', `/api/ai/answers/${encodeURIComponent(r.id)}`, { answer, scope: JSON.parse(where) })
      onSaved()
    } catch (e) {
      setError((e as Error).message)
    } finally {
      setBusy(false)
    }
  }
  return (
    <div className="grid gap-2">
      <textarea
        autoFocus
        rows={3}
        maxLength={2000}
        aria-label={`Answer on ${r.about}`}
        value={answer}
        onChange={(e) => setAnswer(e.target.value)}
        className={areaClass}
      />
      <label className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
        Where it applies
        <select aria-label="Where it applies" value={where} onChange={(e) => setWhere(e.target.value)} className={cn(inputClass, 'w-56')}>
          {options.map((s) => (
            <option key={scopeKey(s.scope)} value={scopeKey(s.scope)}>
              {s.words}
            </option>
          ))}
        </select>
      </label>
      {error && (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      )}
      <div className="flex gap-2">
        <Button size="xs" variant="outline" onClick={onCancel} disabled={busy}>
          Cancel
        </Button>
        <Button size="xs" onClick={save} disabled={busy}>
          Save
        </Button>
      </div>
    </div>
  )
}
