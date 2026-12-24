import * as Clipboard from 'expo-clipboard'
import { Check, Copy, Pencil, Trash2, type LucideIcon } from 'lucide-react-native'
import { useCallback, useEffect, useState } from 'react'
import { Keyboard, Pressable, Text, View } from 'react-native'
import { routeIfSignedOut } from '../api/signedOut'
import { CardButton, Fold, NoteLine, Pill } from '../dispatch/cards/parts'
import { Markdown } from '../markdown'
import type { PairedServer } from '../servers/store'
import { BottomDrawer } from '../ui/BottomDrawer'
import { PageField } from '../ui/PageField'
import { SheetHeader } from '../ui/SheetHeader'
import { colors, feedback, radii, spacing, themedStyleSheet, typography, useColorScheme } from '../ui/theme'
import { addStep, deleteStep, dropStep, editStep, keepStep, readList, restoreStep, tickStep, undoDrop } from './api'
import { cut, failureText, fromWords, listTitle, ordered, readFailureText, workTitle, type DeletedStep, type DeployList, type Step, type Target, type When } from './model'

type Reload = (list?: DeployList) => unknown
type Act = 'tick' | 'keep' | 'drop' | 'undo' | 'delete' | 'restore'
type Save = (step: Step, text: string, when: When | '') => Promise<boolean>

const COPIED_MS = 2000
const UNDO_MS = 8000

const WHEN: { id: When | ''; label: string }[] = [
  { id: '', label: 'Yardbell picks' },
  { id: 'before', label: 'Before the deploy' },
  { id: 'after', label: 'After the deploy' }
]

function send(server: PairedServer, what: Act, step: Step, done?: boolean) {
  if (what === 'tick') return tickStep(server, step.id, done ?? true)
  if (what === 'keep') return keepStep(server, step.id)
  if (what === 'drop') return dropStep(server, step.id)
  if (what === 'delete') return deleteStep(server, step.id)
  if (what === 'restore') return restoreStep(server, step.id)
  return undoDrop(server, step.id)
}

function WhenChoices({ value, onChange }: { value: When | ''; onChange: (when: When | '') => void }) {
  useColorScheme()
  return (
    <View style={styles.choices} accessibilityRole="radiogroup" accessibilityLabel="When">
      {WHEN.map((w) => (
        <Pressable
          key={w.id}
          onPress={() => onChange(w.id)}
          accessibilityRole="radio"
          accessibilityState={{ checked: value === w.id }}
          hitSlop={4}
          style={({ pressed }) => [styles.choice, value === w.id && styles.chosen, pressed && styles.pressed]}
        >
          <Text style={[styles.choiceText, value === w.id && styles.chosenText]}>{w.label}</Text>
        </Pressable>
      ))}
    </View>
  )
}

function EditRow({ step, busy, save, onDone }: { step: Step; busy: boolean; save: Save; onDone: () => void }) {
  useColorScheme()
  const [text, setText] = useState(step.text)
  const [when, setWhen] = useState<When | ''>(step.when)
  const submit = async () => {
    if (!(await save(step, text.trim(), when))) return
    Keyboard.dismiss()
    onDone()
  }
  return (
    <View style={styles.row}>
      <View style={styles.boxSpace} />
      <View style={styles.editor}>
        <PageField value={text} onChangeText={setText} placeholder="What to do in production" accessibilityLabel="Step" multiline autoFocus />
        <WhenChoices value={when} onChange={setWhen} />
        <View style={styles.buttons}>
          <SmallButton label="Save" disabled={busy || !text.trim()} onPress={() => void submit()} />
          <SmallButton label="Cancel" onPress={onDone} />
        </View>
      </View>
    </View>
  )
}

function IconButton({ icon: Icon, label, hint, disabled, onPress }: { icon: LucideIcon; label: string; hint?: string; disabled: boolean; onPress: () => void }) {
  useColorScheme()
  return (
    <Pressable
      onPress={onPress}
      disabled={disabled}
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityHint={hint}
      accessibilityState={{ disabled }}
      hitSlop={6}
      style={({ pressed }) => [styles.iconButton, pressed && styles.pressed, disabled && styles.disabled]}
    >
      <Icon size={15} color={colors.textMuted} strokeWidth={2} />
    </Pressable>
  )
}

export function DeletedBar({ onUndo }: { onUndo: () => void }) {
  useColorScheme()
  return (
    <View style={styles.undoBar} accessibilityRole="alert">
      <Text style={styles.undoText}>Deleted</Text>
      <Pressable onPress={onUndo} accessibilityRole="button" accessibilityLabel="Undo the delete" hitSlop={10}>
        <Text style={styles.link}>Undo</Text>
      </Pressable>
    </View>
  )
}

function TickBox({ step, disabled, onTick }: { step: Step; disabled: boolean; onTick: (done: boolean) => void }) {
  const done = step.status === 'done'
  return (
    <Pressable
      onPress={() => onTick(!done)}
      disabled={disabled}
      accessibilityRole="checkbox"
      accessibilityLabel={done ? `Done: ${step.text}` : `Mark as done: ${step.text}`}
      accessibilityState={{ checked: done, disabled }}
      hitSlop={10}
      style={({ pressed }) => [styles.box, done && styles.boxOn, pressed && styles.pressed]}
    >
      {done ? <Check size={13} color={colors.bgBase} strokeWidth={3} /> : null}
    </Pressable>
  )
}

type RowProps = { step: Step; busy: boolean; act: (what: Act, step: Step, done?: boolean) => void; save: Save; fail: (text: string) => void }

function Row({ step, busy, act, save, fail }: RowProps) {
  useColorScheme()
  const [copied, setCopied] = useState(false)
  const [editing, setEditing] = useState(false)
  useEffect(() => {
    if (!copied) return
    const later = setTimeout(() => setCopied(false), COPIED_MS)
    return () => clearTimeout(later)
  }, [copied])
  const { status } = step
  const tickable = status === 'open' || status === 'done'
  const settled = status === 'done' || status === 'dropped'
  const notes = [step.masked ? '(a value was taken out)' : '', step.unlisted ? '(no longer listed)' : ''].filter(Boolean).join(' ')
  const copy = () =>
    Clipboard.setStringAsync(step.command)
      .then(() => setCopied(true))
      .catch(() => fail('Could not copy the command.'))
  if (editing) return <EditRow step={step} busy={busy} save={save} onDone={() => setEditing(false)} />
  return (
    <View style={[styles.row, settled && styles.settled]}>
      {tickable ? <TickBox step={step} disabled={busy} onTick={(done) => act('tick', step, done)} /> : <View style={styles.boxSpace} />}
      <View style={styles.words}>
        {step.when === 'before' || status === 'suggested' ? (
          <View style={styles.pills}>
            {step.when === 'before' ? <Pill badge={{ label: 'Before the deploy', tone: 'warn' }} /> : null}
            {status === 'suggested' ? <Pill badge={{ label: 'Suggested', tone: 'muted' }} /> : null}
          </View>
        ) : null}
        <View style={status === 'dropped' && styles.dropped}>
          <Markdown text={notes ? `${step.text} ${notes}` : step.text} />
        </View>
        <Text style={styles.small}>{`${fromWords(step.from)}${status === 'dropped' ? ' · dropped' : ''}`}</Text>
        <View style={styles.buttons}>
          {step.command ? <SmallButton label={copied ? 'Copied' : 'Copy'} icon onPress={copy} /> : null}
          {status === 'suggested' ? <SmallButton label="Keep" disabled={busy} onPress={() => act('keep', step)} /> : null}
          {status === 'open' || status === 'suggested' ? <SmallButton label="Drop" disabled={busy} onPress={() => act('drop', step)} /> : null}
          {status === 'dropped' ? <SmallButton label="Undo" disabled={busy} onPress={() => act('undo', step)} /> : null}
          <View style={styles.icons}>
            {status !== 'dropped' ? <IconButton icon={Pencil} label="Edit step" disabled={busy} onPress={() => setEditing(true)} /> : null}
            <IconButton icon={Trash2} label="Delete step" hint="Deletes the step. You can undo that" disabled={busy} onPress={() => act('delete', step)} />
          </View>
        </View>
      </View>
    </View>
  )
}

function SmallButton({ label, onPress, disabled = false, icon = false }: { label: string; onPress: () => void; disabled?: boolean; icon?: boolean }) {
  useColorScheme()
  return (
    <Pressable
      onPress={onPress}
      disabled={disabled}
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={{ disabled }}
      hitSlop={6}
      style={({ pressed }) => [styles.smallButton, pressed && styles.pressed, disabled && styles.disabled]}
    >
      {icon ? <Copy size={13} color={colors.accentBlue} strokeWidth={2.2} /> : null}
      <Text style={styles.link}>{label}</Text>
    </Pressable>
  )
}

type Props = {
  server: PairedServer
  list: DeployList
  reload: Reload
  limit?: number
  onDropped?: (id: string) => void
  onDeleted?: (id: string) => void
}

export function useUndoDelete(server: PairedServer, reload: Reload, fail: (text: string) => void) {
  const [deleted, setDeleted] = useState<string | null>(null)
  useEffect(() => {
    if (!deleted) return
    const later = setTimeout(() => setDeleted(null), UNDO_MS)
    return () => clearTimeout(later)
  }, [deleted])
  const undo = async () => {
    const id = deleted
    setDeleted(null)
    if (!id) return
    try {
      const got = await restoreStep(server, id)
      await reload(got.list)
    } catch (caught) {
      if (!routeIfSignedOut(caught, server.id)) fail(failureText(caught))
    }
  }
  return { deleted, setDeleted, undo }
}

export function DeploySteps({ server, list, reload, limit, onDropped, onDeleted }: Props) {
  useColorScheme()
  const [all, setAll] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const own = useUndoDelete(server, reload, setError)
  const { todo, done } = ordered(list.steps)
  const { shown, more } = cut(todo, all ? undefined : limit)

  const act = async (what: Act, step: Step, ticked?: boolean) => {
    setBusy(true)
    setError(null)
    try {
      const got = await send(server, what, step, ticked)
      if (what === 'drop') onDropped?.(step.id)
      if (what === 'delete') (onDeleted ?? own.setDeleted)(step.id)
      await reload(got.list)
    } catch (caught) {
      if (!routeIfSignedOut(caught, server.id)) setError(failureText(caught))
    }
    setBusy(false)
  }
  const save: Save = async (step, text, when) => {
    setBusy(true)
    setError(null)
    try {
      const got = await editStep(server, step.id, text, when || undefined)
      await reload(got.list)
      return true
    } catch (caught) {
      if (!routeIfSignedOut(caught, server.id)) setError(failureText(caught))
      return false
    } finally {
      setBusy(false)
    }
  }
  const row = (step: Step) => (
    <Row key={step.id} step={step} busy={busy} act={(what, s, ticked) => void act(what, s, ticked)} save={save} fail={setError} />
  )

  return (
    <View style={styles.list}>
      {shown.map(row)}
      {more ? (
        <Pressable onPress={() => setAll(true)} accessibilityRole="button" hitSlop={8} style={styles.more}>
          <Text style={styles.link}>{more}</Text>
        </Pressable>
      ) : null}
      {done.length ? (
        <Fold key={todo.length ? 'some' : 'none'} summary={`Done ${done.length}`} startsOpen={!todo.length}>
          <View style={styles.list}>{done.map(row)}</View>
        </Fold>
      ) : null}
      {own.deleted ? <DeletedBar onUndo={() => void own.undo()} /> : null}
      {error ? <NoteLine text={error} tone="error" /> : null}
    </View>
  )
}

type DeletedProps = { server: PairedServer; steps: DeletedStep[]; onRestored: () => unknown; fail: (text: string) => void }

export function DeletedSteps({ server, steps, onRestored, fail }: DeletedProps) {
  useColorScheme()
  const [busy, setBusy] = useState(false)
  if (!steps.length) return null
  const restore = async (step: DeletedStep) => {
    setBusy(true)
    try {
      await restoreStep(server, step.id)
      await onRestored()
    } catch (caught) {
      if (!routeIfSignedOut(caught, server.id)) fail(failureText(caught))
    }
    setBusy(false)
  }
  return (
    <Fold summary={`Deleted in the last day ${steps.length}`}>
      <View style={styles.list}>
        {steps.map((step) => (
          <View key={step.id} style={[styles.row, styles.settled]}>
            <View style={styles.boxSpace} />
            <View style={styles.words}>
              <Markdown text={step.text} />
              <Text style={styles.small}>{workTitle(step.work)}</Text>
              <View style={styles.buttons}>
                <SmallButton label="Restore" disabled={busy} onPress={() => void restore(step)} />
              </View>
            </View>
          </View>
        ))}
      </View>
    </Fold>
  )
}

type AddProps = { server: PairedServer; target: Target | 'ticket'; onAdded: (list: DeployList) => unknown }

export function AddStep({ server, target, onAdded }: AddProps) {
  useColorScheme()
  const [text, setText] = useState('')
  const [ticket, setTicket] = useState('')
  const [when, setWhen] = useState<When | ''>('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const asksTicket = target === 'ticket'
  const ready = text.trim() && (!asksTicket || ticket.trim())

  const add = async () => {
    setBusy(true)
    setError(null)
    try {
      const got = await addStep(server, asksTicket ? { ticket: ticket.trim() } : target, text.trim(), when || undefined)
      setText('')
      Keyboard.dismiss()
      await onAdded(got.list)
    } catch (caught) {
      if (!routeIfSignedOut(caught, server.id)) setError(failureText(caught))
    }
    setBusy(false)
  }

  return (
    <View style={styles.add}>
      {asksTicket ? (
        <PageField value={ticket} onChangeText={setTicket} placeholder="Ticket" accessibilityLabel="Ticket" autoCapitalize="characters" autoCorrect={false} />
      ) : null}
      <PageField value={text} onChangeText={setText} placeholder="What to do in production" accessibilityLabel="Step" multiline />
      <WhenChoices value={when} onChange={setWhen} />
      {error ? <NoteLine text={error} tone="error" /> : null}
      <CardButton label="Add a step" busy={busy} disabled={busy || !ready} onPress={() => void add()} />
    </View>
  )
}

export function DeployStepsOf({ server, id, target }: { server: PairedServer; id?: string; target: Target | null }) {
  useColorScheme()
  const [list, setList] = useState<DeployList | null>(null)
  const [reading, setReading] = useState(Boolean(id))
  const [failed, setFailed] = useState<string | null>(null)
  const read = useCallback(
    async (of: string) => {
      setFailed(null)
      try {
        setList(await readList(server, of))
      } catch (caught) {
        if (!routeIfSignedOut(caught, server.id)) setFailed(readFailureText(caught))
      }
      setReading(false)
    },
    [server]
  )
  useEffect(() => {
    setList(null)
    setFailed(null)
    setReading(Boolean(id))
    if (id) void read(id)
  }, [id, read])

  const to: Target | null = list ? { list: list.id } : target
  const again = list?.id ?? id
  const retry = (of: string) => {
    setReading(true)
    void read(of)
  }
  return (
    <View style={styles.of}>
      {list ? <Text style={styles.small}>{`${listTitle(list)} · ${list.stage_label}`}</Text> : null}
      {failed ? (
        <View style={styles.failed}>
          <NoteLine text={failed} tone="error" />
          {again ? <SmallButton label="Retry" disabled={reading} onPress={() => retry(again)} /> : null}
        </View>
      ) : null}
      {list ? (
        <DeploySteps server={server} list={list} reload={(fresh) => (fresh ? setList(fresh) : read(list.id))} />
      ) : reading ? (
        <Text style={styles.small}>Reading the steps…</Text>
      ) : failed ? null : (
        <Text style={styles.small}>No deploy steps yet.</Text>
      )}
      {to && (list || !reading) ? <AddStep server={server} target={to} onAdded={setList} /> : null}
    </View>
  )
}

export function StepsLine({ server, list, text, onChange }: { server: PairedServer; list: string; text: string | null; onChange?: () => unknown }) {
  useColorScheme()
  const [open, setOpen] = useState(false)
  if (!text) return null
  const close = () => {
    setOpen(false)
    onChange?.()
  }
  return (
    <>
      <Pressable onPress={() => setOpen(true)} accessibilityRole="button" accessibilityLabel={`${text}. Open the list`} hitSlop={8} style={styles.line}>
        <Text style={styles.link}>{text}</Text>
      </Pressable>
      <BottomDrawer visible={open} onClose={close}>
        <SheetHeader title="Deploy steps" onClose={close} />
        <View style={styles.sheet}>
          <DeployStepsOf server={server} id={list} target={null} />
        </View>
      </BottomDrawer>
    </>
  )
}

const styles = themedStyleSheet(() => ({
  list: { gap: spacing.md },
  row: { flexDirection: 'row', gap: 10, alignItems: 'flex-start' },
  settled: { opacity: 0.75 },
  words: { flex: 1, minWidth: 0, gap: spacing.xs, alignItems: 'stretch' },
  pills: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.xs },
  dropped: { opacity: 0.6 },
  box: {
    marginTop: 1,
    width: 22,
    height: 22,
    borderRadius: 6,
    borderWidth: 1.5,
    borderColor: colors.choiceBorder,
    alignItems: 'center',
    justifyContent: 'center'
  },
  boxOn: { backgroundColor: colors.textPrimary, borderColor: colors.textPrimary },
  boxSpace: { width: 22 },
  small: { fontSize: typography.metaSize, lineHeight: 17, color: colors.textMuted },
  buttons: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.lg },
  smallButton: { flexDirection: 'row', alignItems: 'center', gap: spacing.xs, minHeight: 32 },
  icons: { flexDirection: 'row', gap: spacing.sm, marginLeft: 'auto' },
  iconButton: { minHeight: 32, minWidth: 32, alignItems: 'center', justifyContent: 'center' },
  editor: { flex: 1, minWidth: 0, gap: spacing.sm },
  undoBar: {
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    paddingHorizontal: spacing.md,
    minHeight: 44,
    borderRadius: radii.control,
    backgroundColor: colors.bgRaised
  },
  undoText: { fontSize: 14, color: colors.textSecondary },
  link: { fontSize: 13, fontWeight: '600', color: colors.accentBlue },
  more: { alignSelf: 'flex-start' },
  add: { gap: spacing.sm },
  choices: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.xs },
  choice: { minHeight: 36, justifyContent: 'center', paddingHorizontal: spacing.md, borderRadius: radii.pill, borderWidth: 1, borderColor: colors.borderSubtle },
  chosen: { backgroundColor: colors.textPrimary, borderColor: colors.textPrimary },
  choiceText: { fontSize: 13, fontWeight: '500', color: colors.textSecondary },
  chosenText: { color: colors.bgBase },
  of: { gap: spacing.md },
  failed: { gap: spacing.xs, alignItems: 'flex-start' },
  line: { alignSelf: 'flex-start', minHeight: 32, justifyContent: 'center' },
  sheet: { paddingHorizontal: spacing.lg, paddingBottom: spacing.xl },
  disabled: { opacity: feedback.disabledOpacity },
  pressed: { opacity: feedback.pressedOpacity }
}))
