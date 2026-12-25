import { useEffect, useRef, useState } from 'react'
import { toast } from 'sonner'
import { Pencil, Plus, Trash2 } from 'lucide-react'
import { api } from '@/pipelines/model'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/class-names'
import { Group, inputClass } from './ui'

type BuiltIn = { key: string; text: string; warning: string; on: boolean }
type Approval = 'prompt' | 'deny'
type Added = { on: boolean; action: string; machine: string; folder?: string; approval: Approval; text?: string }
type View = { built_in: BuiltIn[]; added: Added[]; any_tool: string; seen: string }

const STEPS: [string, string][] = [
  ['stop_session', 'Stopping a session'],
  ['remove_worktree', 'Removing a worktree'],
  ['any', 'Either']
]
const APPROVALS: [Approval, string][] = [
  ['prompt', 'Ask me first'],
  ['deny', 'Never']
]
const BLANK: Added = { on: true, action: 'stop_session', machine: 'any', folder: '', approval: 'prompt' }

// With the stamp of the rules this page showed, so the server refuses a save that would put back
// what another tab or Undo changed since.
function body(view: View): object {
  const switches = Object.fromEntries(view.built_in.map((b) => [b.key, b.on]))
  const added = view.added.map(({ on, action, machine, folder, approval }) => ({ on, action, machine, folder: folder || '', approval }))
  return { seen: view.seen, rules: { ...switches, added } }
}

const sameRule = (x: Added, y: Added) => x.action === y.action && x.machine === y.machine && (x.folder || '') === (y.folder || '') && x.approval === y.approval

function Check({ label, checked, onChange, children }: { label: string; checked: boolean; onChange: (on: boolean) => void; children?: React.ReactNode }) {
  return (
    <label className="flex min-w-0 grow items-start gap-3 py-3">
      <input type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} aria-label={label} className="mt-0.5 size-4 shrink-0 accent-foreground" />
      <span className="min-w-0 space-y-1">
        <span className="block text-[13px] font-medium">{label}</span>
        {children}
      </span>
    </label>
  )
}

function RuleForm({ start, machines, onSave, onCancel }: { start: Added; machines: string[]; onSave: (rule: Added) => void; onCancel: () => void }) {
  const [rule, setRule] = useState<Added>(start)
  const set = (part: Partial<Added>) => setRule((r) => ({ ...r, ...part }))
  return (
    <form
      data-ai-rule-form
      className="flex flex-wrap items-end gap-3 py-3"
      onSubmit={(e) => {
        e.preventDefault()
        onSave(rule)
      }}
    >
      <label className="grid gap-1 text-xs font-medium">
        The AI
        <select aria-label="What the rule does" value={rule.approval} onChange={(e) => set({ approval: e.target.value as Approval })} className={cn(inputClass, 'w-36')}>
          {APPROVALS.map(([v, l]) => (
            <option key={v} value={v}>
              {l}
            </option>
          ))}
        </select>
      </label>
      <label className="grid gap-1 text-xs font-medium">
        Step
        <select aria-label="Step" value={rule.action} onChange={(e) => set({ action: e.target.value })} className={cn(inputClass, 'w-44')}>
          {STEPS.map(([v, l]) => (
            <option key={v} value={v}>
              {l}
            </option>
          ))}
        </select>
      </label>
      <label className="grid gap-1 text-xs font-medium">
        Machine
        <select aria-label="Machine" value={rule.machine} onChange={(e) => set({ machine: e.target.value })} className={cn(inputClass, 'w-32')}>
          <option value="any">Any</option>
          {machines.map((m) => (
            <option key={m} value={m}>
              {m}
            </option>
          ))}
        </select>
      </label>
      <label className="grid gap-1 text-xs font-medium">
        Folder
        <input
          aria-label="Folder"
          value={rule.folder || ''}
          onChange={(e) => set({ folder: e.target.value })}
          placeholder="Any, or acme/web"
          spellCheck={false}
          maxLength={300}
          className={cn(inputClass, 'w-48')}
        />
      </label>
      <div className="flex gap-2">
        <Button type="submit" size="sm">
          Save rule
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </form>
  )
}

export function AiRulesGroup({ machines, seen }: { machines: string[]; seen?: string }) {
  const [view, setView] = useState<View | null>(null)
  const [edit, setEdit] = useState<{ at: number | 'new'; over: string } | null>(null)
  // A change made while a save is on its way goes after it, on the rules and the stamp it returns,
  // so the server does not take it for one from a page that missed a change.
  const latest = useRef<View | null>(null)
  const saving = useRef<Promise<unknown>>(Promise.resolve())
  const show = (next: View) => {
    latest.current = next
    setView(next)
  }

  async function load() {
    try {
      show(await api<View>('GET', '/api/ai-rules'))
    } catch (e) {
      toast.error(`Could not read the AI's rules: ${(e as Error).message}`)
    }
  }
  useEffect(() => {
    void load()
  }, [seen])

  function save(change: (from: View) => View, said: string): Promise<boolean> {
    const done = saving.current.then(async () => {
      if (!latest.current) return false
      try {
        show(await api<View>('POST', '/api/ai-rules', body(change(latest.current))))
        toast(said)
        return true
      } catch (e) {
        toast.error((e as Error).message)
        await load()
        return false
      }
    })
    saving.current = done
    return done
  }

  if (!view) return null
  // A rule being edited is found by its place in the list, which a change made elsewhere can move.
  const editing = edit && (edit.at === 'new' || edit.over === view.seen) ? edit.at : null
  const setEditing = (at: number | 'new' | null) => setEdit(at === null ? null : { at, over: view.seen })
  const switched = (b: BuiltIn, on: boolean) =>
    void save((v) => ({ ...v, built_in: v.built_in.map((x) => (x.key === b.key ? { ...x, on } : x)) }), `${on ? 'On' : 'Off'}: ${b.text}.`)
  // By what the rule says rather than its place, which a save still on its way can move.
  const setAdded = (change: (added: Added[]) => Added[], said: string) => save((v) => ({ ...v, added: change(v.added) }), said)

  return (
    <Group
      title="AI rules"
      description="When the AI may stop sessions and remove worktrees. Yardbell checks them at the moment of each step and refuses what one does not allow. Only you change them here: the AI, Dispatch and outside tools can read them, not change them."
      action={
        editing === null && (
          <Button variant="outline" size="sm" onClick={() => setEditing('new')}>
            <Plus className="size-3.5" /> Add rule
          </Button>
        )
      }
    >
      <div data-ai-rules>
        {view.built_in.map((b) => (
          <div key={b.key} data-ai-rule={b.key} className="border-t border-border first:border-t-0">
            <Check label={b.text} checked={b.on} onChange={(on) => switched(b, on)}>
              {b.warning && <span className="block text-xs leading-relaxed text-amber-700 dark:text-amber-300">{b.warning}</span>}
            </Check>
          </div>
        ))}
        {view.added.map((a, i) =>
          editing === i ? (
            <div key={i} className="border-t border-border">
              <RuleForm
                start={a}
                machines={machines}
                onCancel={() => setEditing(null)}
                onSave={(rule) =>
                  void setAdded(
                    (added) => added.map((x) => (sameRule(x, a) ? rule : x)),
                    'Rule saved.'
                  ).then((ok) => ok && setEditing(null))
                }
              />
            </div>
          ) : (
            <div key={i} data-ai-added={i} className="flex items-start gap-2 border-t border-border">
              <Check label={a.text || ''} checked={a.on} onChange={(on) => void setAdded((added) => added.map((x) => (sameRule(x, a) ? { ...x, on } : x)), `${on ? 'On' : 'Off'}: ${a.text}.`)}>
                <span className="block text-xs text-muted-foreground">Added by you</span>
              </Check>
              <div className="flex shrink-0 gap-1 py-2.5">
                <Button variant="ghost" size="icon" aria-label={`Edit ${a.text}`} onClick={() => setEditing(i)}>
                  <Pencil className="size-3.5" />
                </Button>
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={`Delete ${a.text}`}
                  onClick={() =>
                    void setAdded(
                      (added) => added.filter((x) => !sameRule(x, a)),
                      'Rule deleted.'
                    )
                  }
                >
                  <Trash2 className="size-3.5" />
                </Button>
              </div>
            </div>
          )
        )}
        {editing === 'new' && (
          <div className="border-t border-border">
            <RuleForm
              start={BLANK}
              machines={machines}
              onCancel={() => setEditing(null)}
              onSave={(rule) => void setAdded((added) => [...added, rule], 'Rule added.').then((ok) => ok && setEditing(null))}
            />
          </div>
        )}
        <p className="border-t border-border py-3 text-xs leading-relaxed text-muted-foreground">{view.any_tool}</p>
      </div>
    </Group>
  )
}
