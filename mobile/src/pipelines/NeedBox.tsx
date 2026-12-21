import { useRef, useState, type ReactNode } from 'react'
import { ScrollView, Text, TextInput, View } from 'react-native'
import { colors, radii, spacing, themedStyleSheet, typography, useColorScheme } from '../ui/theme'
import type { Definition, Run } from './model'
import { Button } from './parts'
import { RunCard } from './RunCard'
import { heldText, needBox, parseLimit, type PauseBox as Pause } from './screenModel'

export type NeedAction = 'answer' | 'retry' | 'accept-tool' | 'pass' | 'fail' | 'token-limit' | 'go-on' | 'did-it' | 'start-next'

type Props = {
  run: Run
  d: Definition
  busy: string | null
  act: (action: NeedAction, value?: string | number) => Promise<boolean>
  onDrop: () => void
  followUps?: ReactNode
}

export function NeedBox({ run, d, busy, act, onDrop, followUps }: Props) {
  useColorScheme()
  const [text, setText] = useState('')
  const [raise, setRaise] = useState('')
  const opened = useRef(Date.now())
  const box = needBox(run, d)
  const primary = box.primary
  const inert = busy !== null
  const limit = parseLimit(raise)

  const decide = (outcome: 'pass' | 'fail') => void act(outcome, Math.round((Date.now() - opened.current) / 1000))
  const send = async () => {
    if (await act('answer', text)) setText('')
  }
  const raiseLimit = async () => {
    if (limit !== null && (await act('token-limit', limit))) setRaise('')
  }

  return (
    <View style={styles.box} accessibilityLabel="This run needs you">
      <Text style={styles.reason}>
        <Text style={styles.strong}>{box.title}</Text>
        {box.reason ? ` · ${box.reason}` : ''}
      </Text>
      {run.card ? <RunCard card={run.card} followUps={followUps} /> : null}
      {box.questions.length ? (
        <View style={styles.questions}>
          {box.questions.map((q, at) => (
            <Text key={at} style={styles.question}>{`${at + 1}. ${q}`}</Text>
          ))}
        </View>
      ) : null}
      {box.help ? <Text style={styles.help}>{box.help}</Text> : null}
      {box.raise ? (
        <View style={styles.raise}>
          <Text style={styles.label}>New limit for this run</Text>
          <View style={styles.raiseRow}>
            <TextInput
              value={raise}
              onChangeText={setRaise}
              placeholder={box.raise.placeholder}
              placeholderTextColor={colors.textMuted}
              keyboardType="number-pad"
              accessibilityLabel="New limit for this run"
              style={[styles.input, styles.limit]}
            />
            <Button label="Raise the limit" busy={busy === 'token-limit'} disabled={inert || limit === null} onPress={() => void raiseLimit()} />
          </View>
        </View>
      ) : null}
      {box.screen ? (
        <ScrollView horizontal style={styles.screen} contentContainerStyle={styles.screenContent}>
          <ScrollView nestedScrollEnabled style={styles.screenInner}>
            <Text style={styles.mono} selectable>
              {box.screen}
            </Text>
          </ScrollView>
        </ScrollView>
      ) : null}
      {box.commandNote ? <Text style={styles.help}>{box.commandNote}</Text> : null}
      {box.answerable ? (
        <TextInput
          value={text}
          onChangeText={setText}
          placeholder="Your answer"
          placeholderTextColor={colors.textMuted}
          accessibilityLabel="Your answer"
          multiline
          style={[styles.input, styles.answer]}
        />
      ) : null}
      <View style={styles.buttons}>
        {box.answerable ? (
          <Button label="Send answer" variant="primary" busy={busy === 'answer'} disabled={inert || !text.trim()} onPress={() => void send()} />
        ) : null}
        {primary ? (
          <Button
            label={primary.label}
            variant={primary.action === 'accept-tool' ? 'primary' : 'outline'}
            busy={busy === primary.action}
            disabled={inert}
            onPress={() => void act(primary.action)}
          />
        ) : null}
        {box.pass ? (
          <Button
            label={box.approval ? 'Approve' : 'Continue on pass'}
            variant={box.approval ? 'primary' : 'outline'}
            busy={busy === 'pass'}
            disabled={inert}
            onPress={() => decide('pass')}
          />
        ) : null}
        {box.fail ? <Button label={box.approval ? 'Reject' : 'Continue on fail'} busy={busy === 'fail'} disabled={inert} onPress={() => decide('fail')} /> : null}
        <Button label="Drop" variant="destructive" busy={busy === 'drop'} disabled={inert} onPress={onDrop} />
      </View>
    </View>
  )
}

type PauseProps = { box: Pause; busy: string | null; act: Props['act']; onDrop: () => void; onOpen: (url: string) => void }

export function PauseBox({ box, busy, act, onDrop, onOpen }: PauseProps) {
  useColorScheme()
  const [note, setNote] = useState('')
  const inert = busy !== null
  return (
    <View style={[styles.box, !box.yours && styles.later]} accessibilityLabel={box.yours ? 'This run needs you' : 'This run goes on by itself'}>
      <Text style={[styles.reason, styles.strong]}>{box.title}</Text>
      {box.steps.map((s) => (
        <Text key={s} style={styles.question} selectable>{`• ${s}`}</Text>
      ))}
      {box.refs.map((ref) => (
        <Text
          key={ref.name}
          style={[styles.question, ref.url ? styles.link : null]}
          accessibilityRole={ref.url ? 'link' : undefined}
          onPress={ref.url ? () => onOpen(ref.url) : undefined}
        >
          {ref.done ? `${ref.name} is done` : ref.name}
        </Text>
      ))}
      {box.help ? <Text style={styles.help}>{box.help}</Text> : null}
      {box.then ? <Text style={styles.help}>{box.then}</Text> : null}
      {box.problem ? <Text style={styles.problem}>{box.problem}</Text> : null}
      {box.screen ? (
        <ScrollView nestedScrollEnabled style={styles.screen} contentContainerStyle={styles.screenContent}>
          <Text style={styles.help} selectable>
            {box.screen}
          </Text>
        </ScrollView>
      ) : null}
      <TextInput
        value={note}
        onChangeText={setNote}
        placeholder="A note for the agent, if you want"
        placeholderTextColor={colors.textMuted}
        accessibilityLabel="A note for the agent"
        multiline
        style={[styles.input, styles.note]}
      />
      <View style={styles.buttons}>
        {box.yours ? <Button label="I did it" variant="primary" busy={busy === 'did-it'} disabled={inert} onPress={() => void act('did-it', note)} /> : null}
        <Button label="Go on now" busy={busy === 'go-on'} disabled={inert} onPress={() => void act('go-on', note)} />
        <Button label="Drop" variant="destructive" busy={busy === 'drop'} disabled={inert} onPress={onDrop} />
      </View>
    </View>
  )
}

export function HeldBox({ run, busy, act }: { run: Run; busy: string | null; act: (action: NeedAction) => Promise<boolean> }) {
  useColorScheme()
  const held = heldText(run)
  if (!held) return null
  if (held.shape === 'plain') return <Text style={styles.help}>{held.reason}</Text>
  return (
    <View style={styles.held} accessibilityRole="summary">
      <Text style={styles.reason}>
        <Text style={styles.strong}>{held.shape === 'says' ? held.reason : 'Held'}</Text>
        {held.shape === 'says' ? null : ` · ${held.reason}`}
      </Text>
      {held.help ? <Text style={styles.help}>{held.help}</Text> : null}
      {held.next ? <Button label="Start next" busy={busy === 'start-next'} disabled={busy !== null} onPress={() => void act('start-next')} /> : null}
      {held.anyway ? <Button label="Start it anyway" busy={busy === 'go-on'} disabled={busy !== null} onPress={() => void act('go-on')} /> : null}
    </View>
  )
}

const styles = themedStyleSheet(() => ({
  box: {
    gap: spacing.sm,
    padding: spacing.md,
    borderRadius: radii.control,
    borderWidth: 1,
    borderColor: colors.statusAmber,
    backgroundColor: colors.agentQuestionTint
  },
  later: { borderColor: colors.borderSubtle, backgroundColor: colors.bgPanel },
  held: { gap: spacing.xs, padding: spacing.md, borderRadius: radii.control, backgroundColor: colors.bgPanel },
  reason: { fontSize: typography.bodySize, lineHeight: 20, color: colors.textPrimary },
  strong: { fontWeight: '700' },
  questions: { gap: spacing.xs },
  question: { fontSize: typography.bodySize, lineHeight: 20, color: colors.textPrimary },
  link: { color: colors.accentBlue },
  help: { fontSize: typography.metaSize, lineHeight: 17, color: colors.textSecondary },
  problem: { fontSize: typography.metaSize, lineHeight: 17, color: colors.statusAmber },
  label: { fontSize: typography.metaSize, color: colors.textSecondary },
  raise: { gap: spacing.xs },
  raiseRow: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm },
  input: {
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.sm,
    borderRadius: radii.control,
    backgroundColor: colors.bgBase,
    color: colors.textPrimary,
    fontSize: typography.bodySize
  },
  limit: { flex: 1, minHeight: 40 },
  answer: { minHeight: 80, maxHeight: 180, textAlignVertical: 'top' },
  note: { minHeight: 52, maxHeight: 140, textAlignVertical: 'top' },
  screen: { maxHeight: 200, borderRadius: radii.tile, backgroundColor: colors.bgRaised },
  screenContent: { padding: spacing.sm },
  screenInner: { maxHeight: 184 },
  mono: { fontFamily: typography.monoFamily, fontSize: 11, lineHeight: 15, color: colors.textPrimary },
  buttons: { gap: spacing.sm, marginTop: spacing.xs }
}))
