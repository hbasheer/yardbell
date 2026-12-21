import { useState } from 'react'
import { Linking, Pressable, StyleSheet, Text, View } from 'react-native'
import { useRouter } from 'expo-router'
import { Check, SquareTerminal, Trash2, Users, Workflow } from 'lucide-react-native'
import { routeIfSignedOut } from '../api/signedOut'
import { Buttons, CardButton, CardFrame, CardHead, NoteLine, Pill } from '../dispatch/cards/parts'
import { Markdown } from '../markdown'
import type { PairedServer } from '../servers/store'
import { ActionSheet } from '../ui/ActionSheet'
import { colors, feedback, spacing, themedStyleSheet, typography, useColorScheme } from '../ui/theme'
import { decideFollowUps, undoFollowUps, type Team } from './api'
import { chosenOf, deletableOf, originOf, outcomeOf, saidAfter, waits, type Choice, type FollowUp, type FollowUpGroup } from './model'

type Props = {
  server: PairedServer
  group: FollowUpGroup
  reload: () => Promise<unknown>
  inList?: boolean
  onDropped?: (ids: string[]) => void
  onDelete?: (ids: string[]) => void
}

type Sending = Choice | 'undo'

export function FollowUps({ server, group, reload, inList = false, onDropped, onDelete }: Props) {
  useColorScheme()
  const [ticked, setTicked] = useState<string[]>([])
  const [sending, setSending] = useState<Sending | null>(null)
  const [question, setQuestion] = useState<{ ids: string[]; teams: Team[] } | null>(null)
  const [said, setSaid] = useState('')
  const [error, setError] = useState<string | null>(null)
  const left = group.items.filter((item) => waits(item, inList))
  const many = left.length > 1
  const ids = chosenOf(group, ticked, inList)
  const later = left.some((item) => item.choice === null && (!inList || item.urgent))
  const deletable = deletableOf(group, ticked)

  const send = async (what: Sending, picked: string[], team?: string) => {
    setSending(what)
    setError(null)
    setSaid('')
    try {
      if (what === 'undo') {
        await undoFollowUps(server, picked)
      } else {
        const reply = await decideFollowUps(server, picked, what, team)
        if (reply.teams) {
          setQuestion({ ids: picked, teams: reply.teams })
        } else {
          setTicked([])
          setSaid(saidAfter(group, what, reply.made ?? []))
          if (what === 'drop') onDropped?.(picked)
        }
      }
    } catch (caught) {
      if (routeIfSignedOut(caught, server.id)) return
      setError(caught instanceof Error && caught.message ? caught.message : 'That could not be saved. Try again.')
    }
    await reload()
    setSending(null)
  }

  const toggle = (id: string) => setTicked(ticked.includes(id) ? ticked.filter((x) => x !== id) : [...ticked, id])
  const button = (choice: Choice, label: string) => (
    <CardButton label={label} busy={sending === choice} disabled={sending !== null || !ids.length} onPress={() => void send(choice, ids)} />
  )

  return (
    <View style={[styles.list, !inList && styles.part]}>
      {inList ? null : (
        <View style={styles.head}>
          <Text style={styles.title} accessibilityRole="header">
            Follow-ups
          </Text>
        </View>
      )}
      {group.items.map((item) => (
        <Row
          key={item.id}
          item={item}
          waiting={waits(item, inList)}
          checked={many ? ticked.includes(item.id) : undefined}
          disabled={sending !== null}
          onToggle={() => toggle(item.id)}
          onUndo={() => void send('undo', [item.id])}
        />
      ))}
      {many ? (
        <Pressable
          onPress={() => setTicked(ids.length < left.length ? left.map((item) => item.id) : [])}
          accessibilityRole="button"
          hitSlop={8}
          style={styles.all}
        >
          <Text style={styles.link}>{ids.length < left.length ? 'Choose all' : 'Choose none'}</Text>
        </Pressable>
      ) : null}
      {said ? <NoteLine text={said} tone="ok" /> : null}
      {error ? <NoteLine text={error} tone="error" /> : null}
      {left.length ? (
        <Buttons>
          {group.now ? button('now', 'Do it now') : null}
          {button('ticket', ids.length > 1 ? `${ids.length} Linear tickets` : 'Linear ticket')}
          {later ? button('later', 'Later') : null}
          {button('drop', 'Drop')}
        </Buttons>
      ) : null}
      {onDelete ? (
        <Pressable
          style={({ pressed }) => [styles.delete, pressed && styles.pressed]}
          onPress={() => onDelete(deletable)}
          disabled={sending !== null || !deletable.length}
          hitSlop={6}
          accessibilityRole="button"
          accessibilityLabel="Delete these follow-ups"
        >
          <Trash2 size={14} color={colors.textMuted} strokeWidth={2} />
          <Text style={styles.deleteText}>Delete</Text>
        </Pressable>
      ) : null}
      <ActionSheet
        visible={question !== null}
        title={question?.ids.length === 1 ? 'Which team gets the ticket?' : 'Which team gets the tickets?'}
        message="Yardbell remembers it for work that has no ticket. You can change it in Settings on the web."
        actions={(question?.teams ?? []).map((team) => ({
          id: team.id,
          label: team.name,
          icon: Users,
          onPress: () => void send('ticket', question!.ids, team.id)
        }))}
        onClose={() => setQuestion(null)}
      />
    </View>
  )
}

type RowProps = {
  item: FollowUp
  waiting: boolean
  checked?: boolean
  disabled: boolean
  onToggle: () => void
  onUndo: () => void
}

function Row({ item, waiting, checked, disabled, onToggle, onUndo }: RowProps) {
  const words = (
    <View style={styles.words}>
      <Markdown text={item.text} />
      {item.urgent ? <Pill badge={{ label: 'Urgent', tone: 'warn' }} /> : null}
      {item.note ? <Text style={styles.small}>{item.note}</Text> : null}
      {waiting ? null : <Outcome item={item} disabled={disabled} onUndo={onUndo} />}
    </View>
  )
  if (!waiting) return <View style={[styles.row, styles.decided]}>{words}</View>
  if (checked === undefined) return <View style={styles.row}>{words}</View>
  return (
    <Pressable
      onPress={onToggle}
      disabled={disabled}
      accessibilityRole="checkbox"
      accessibilityLabel={item.text}
      accessibilityState={{ checked, disabled }}
      style={({ pressed }) => [styles.row, styles.choice, pressed && styles.pressed]}
    >
      <View style={[styles.box, checked && styles.boxOn]}>{checked ? <Check size={13} color={colors.bgBase} strokeWidth={3} /> : null}</View>
      {words}
    </Pressable>
  )
}

function Outcome({ item, disabled, onUndo }: { item: FollowUp; disabled: boolean; onUndo: () => void }) {
  const words = outcomeOf(item)
  const made = item.busy ? undefined : item.made
  if (made) {
    return (
      <Pressable onPress={() => void Linking.openURL(made.url).catch(() => {})} accessibilityRole="link" accessibilityLabel={`Open ${made.id}`} hitSlop={8} style={styles.outcome}>
        <Text style={styles.link}>{words}</Text>
      </Pressable>
    )
  }
  return (
    <View style={styles.outcome}>
      <Text style={styles.small}>{words}</Text>
      {item.choice === 'drop' && !item.busy ? (
        <Pressable onPress={onUndo} disabled={disabled} accessibilityRole="button" accessibilityLabel="Undo the drop" hitSlop={10}>
          <Text style={styles.link}>Undo</Text>
        </Pressable>
      ) : null}
    </View>
  )
}

export function FollowUpCard(props: Omit<Props, 'inList'>) {
  useColorScheme()
  const router = useRouter()
  const { title, where, href } = originOf(props.group, props.server.id)
  return (
    <CardFrame>
      <Pressable
        onPress={() => router.push(href as never)}
        disabled={!href}
        accessibilityRole={href ? 'link' : undefined}
        accessibilityLabel={href ? `Open ${title}` : undefined}
        style={({ pressed }) => pressed && styles.pressed}
      >
        <CardHead icon={props.group.from.kind === 'run' ? Workflow : SquareTerminal} title={title} where={where} whereLines={2} />
      </Pressable>
      <FollowUps {...props} inList />
    </CardFrame>
  )
}

const styles = themedStyleSheet(() => ({
  list: { gap: spacing.sm },
  part: { paddingBottom: spacing.md, borderBottomWidth: StyleSheet.hairlineWidth, borderBottomColor: colors.borderSubtle },
  head: { flexDirection: 'row', alignItems: 'center' },
  title: { fontSize: typography.metaSize, fontWeight: '600', color: colors.textSecondary },
  row: { flexDirection: 'row', gap: 10, alignItems: 'flex-start' },
  choice: { minHeight: 44, paddingVertical: 6 },
  decided: { opacity: 0.75 },
  words: { flex: 1, minWidth: 0, gap: spacing.xs, alignItems: 'flex-start' },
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
  small: { fontSize: typography.metaSize, lineHeight: 17, color: colors.textMuted },
  outcome: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm },
  all: { alignSelf: 'flex-start' },
  link: { fontSize: 13, fontWeight: '600', color: colors.accentBlue },
  delete: { alignSelf: 'flex-end', flexDirection: 'row', alignItems: 'center', gap: 5, minHeight: 36, paddingHorizontal: spacing.sm },
  deleteText: { fontSize: 13, fontWeight: '500', color: colors.textMuted },
  pressed: { opacity: feedback.pressedOpacity }
}))
