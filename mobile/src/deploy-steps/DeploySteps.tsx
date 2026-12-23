import * as Clipboard from 'expo-clipboard'
import { Check, Copy } from 'lucide-react-native'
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
import { addStep, dropStep, keepStep, readList, tickStep, undoDrop } from './api'
import { cut, failureText, fromWords, listTitle, ordered, readFailureText, type DeployList, type Step, type Target, type When } from './model'

type Reload = (list?: DeployList) => unknown
type Act = 'tick' | 'keep' | 'drop' | 'undo'

const COPIED_MS = 2000

const WHEN: { id: When | ''; label: string }[] = [
  { id: '', label: 'Yardbell picks' },
  { id: 'before', label: 'Before the deploy' },
  { id: 'after', label: 'After the deploy' }
]

function send(server: PairedServer, what: Act, step: Step, done?: boolean) {
  if (what === 'tick') return tickStep(server, step.id, done ?? true)
  if (what === 'keep') return keepStep(server, step.id)
  if (what === 'drop') return dropStep(server, step.id)
  return undoDrop(server, step.id)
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

type RowProps = { step: Step; busy: boolean; act: (what: Act, step: Step, done?: boolean) => void; fail: (text: string) => void }

function Row({ step, busy, act, fail }: RowProps) {
  useColorScheme()
  const [copied, setCopied] = useState(false)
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
        {step.command || status !== 'done' ? (
          <View style={styles.buttons}>
            {step.command ? <SmallButton label={copied ? 'Copied' : 'Copy'} icon onPress={copy} /> : null}
            {status === 'suggested' ? <SmallButton label="Keep" disabled={busy} onPress={() => act('keep', step)} /> : null}
            {status === 'open' || status === 'suggested' ? <SmallButton label="Drop" disabled={busy} onPress={() => act('drop', step)} /> : null}
            {status === 'dropped' ? <SmallButton label="Undo" disabled={busy} onPress={() => act('undo', step)} /> : null}
          </View>
        ) : null}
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

type Props = { server: PairedServer; list: DeployList; reload: Reload; limit?: number; onDropped?: (id: string) => void }

export function DeploySteps({ server, list, reload, limit, onDropped }: Props) {
  useColorScheme()
  const [all, setAll] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const { todo, done } = ordered(list.steps)
  const { shown, more } = cut(todo, all ? undefined : limit)

  const act = async (what: Act, step: Step, ticked?: boolean) => {
    setBusy(true)
    setError(null)
    try {
      const got = await send(server, what, step, ticked)
      if (what === 'drop') onDropped?.(step.id)
      await reload(got.list)
    } catch (caught) {
      if (!routeIfSignedOut(caught, server.id)) setError(failureText(caught))
    }
    setBusy(false)
  }
  const row = (step: Step) => <Row key={step.id} step={step} busy={busy} act={(what, s, ticked) => void act(what, s, ticked)} fail={setError} />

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
      {error ? <NoteLine text={error} tone="error" /> : null}
    </View>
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
      <View style={styles.choices} accessibilityRole="radiogroup">
        {WHEN.map((w) => (
          <Pressable
            key={w.id}
            onPress={() => setWhen(w.id)}
            accessibilityRole="radio"
            accessibilityState={{ checked: when === w.id }}
            hitSlop={4}
            style={({ pressed }) => [styles.choice, when === w.id && styles.chosen, pressed && styles.pressed]}
          >
            <Text style={[styles.choiceText, when === w.id && styles.chosenText]}>{w.label}</Text>
          </Pressable>
        ))}
      </View>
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
