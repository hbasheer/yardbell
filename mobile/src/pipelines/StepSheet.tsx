import { useQuery } from '@tanstack/react-query'
import { ChevronRight, RotateCw } from 'lucide-react-native'
import { memo, useMemo, useState } from 'react'
import { ActivityIndicator, FlatList, Pressable, ScrollView, Text, View } from 'react-native'
import { Markdown } from '../markdown'
import type { PairedServer } from '../servers/store'
import { BottomDrawer } from '../ui/BottomDrawer'
import { DisclosureChevron } from '../ui/DisclosureChevron'
import { NavBarButton } from '../ui/NavBarButton'
import { SheetHeader } from '../ui/SheetHeader'
import { colors, feedback, radii, spacing, themedStyleSheet, typography, useColorScheme } from '../ui/theme'
import { stepTranscript, type StepTranscript, type TranscriptItem } from './api'
import { STEP_KINDS, clock, nodeState, type Definition, type Run, type Step } from './model'
import { Folded, HistoryList, Section } from './parts'
import { pipelinesKey } from './queries'
import { RunCard } from './RunCard'
import { historyRows, logTail, passed, stepCard, stepFacts, stepWhere, transcriptParts, type StepFact, type TranscriptPart } from './screenModel'

type Props = {
  server: PairedServer
  run: Run
  d: Definition
  step: Step | null
  onClose: () => void
  onOpenConversation: () => void
}

export function StepSheet({ server, run, d, step, onClose, onOpenConversation }: Props) {
  useColorScheme()
  return (
    <BottomDrawer visible={step !== null} onClose={onClose} fillAvailable contentScrollable={false}>
      {step ? <StepBody server={server} run={run} d={d} step={step} onClose={onClose} onOpenConversation={onOpenConversation} /> : null}
    </BottomDrawer>
  )
}

function StepBody({ server, run, d, step, onClose, onOpenConversation }: Props & { step: Step }) {
  useColorScheme()
  const st = run.steps?.[step.id]
  const n = nodeState(run, step)
  const where = stepWhere(run, step)
  const times = historyRows(run, d, step.id)
  const [logOpen, setLogOpen] = useState(!passed(st))
  const [whole, setWhole] = useState(false)
  const transcript = useQuery({
    queryKey: [...pipelinesKey(server.id), 'transcript', run.id, step.id, st?.runs ?? 0, st?.ended ?? ''],
    queryFn: () => stepTranscript(server, run.id, step.id),
    enabled: Boolean(st),
    staleTime: Infinity,
    retry: false,
    meta: { serverId: server.id }
  })
  const canReread = Boolean(transcript.data?.available || transcript.isError)
  const t = transcript.data?.available ? transcript.data.transcript : undefined
  const parts = useMemo(() => (t ? transcriptParts(t.items) : []), [t])
  const log = logTail(parts, st, whole)

  const header = (
    <View style={styles.body}>
      {!st ? <Text style={styles.help}>The run has not reached this step.</Text> : null}
      {st?.overridden ? <Text style={styles.warn}>Passed by a person after its command failed.</Text> : null}
      {st?.report ? (
        <Section title="Report">
          <Text style={styles.text} selectable>
            {st.report}
          </Text>
        </Section>
      ) : null}
      {st?.sections ? <RunCard card={stepCard(st.sections)} /> : null}
      {st?.details?.length ? (
        <Section title="Details">
          {st.details.map((x) => (
            <Text key={x} style={styles.text}>{`• ${x}`}</Text>
          ))}
        </Section>
      ) : null}
      {st?.answer ? (
        <Section title="Your answer">
          <Text style={styles.text} selectable>
            {st.answer}
          </Text>
        </Section>
      ) : null}
      {st?.ran ? (
        <Text style={styles.help}>
          {`Its command ${st.ran.passed ? 'passed' : 'failed'}: `}
          <Text style={styles.mono}>{st.ran.command}</Text>
        </Text>
      ) : null}
      <Facts facts={stepFacts(run, step, n)} />
      {where.length ? (
        <Folded title="Where it ran">
          <Facts facts={where} />
        </Folded>
      ) : null}
      {times.length > 1 ? (
        <Folded title="Each time it ran" count={times.length}>
          <HistoryList rows={times} clockOf={(at) => clock(at)} />
        </Folded>
      ) : null}
      {st ? (
        <Section
          title="Transcript"
          note={t?.summary}
          trailing={
            canReread ? (
              <NavBarButton icon={RotateCw} accessibilityLabel="Read again" disabled={transcript.isFetching} onPress={() => void transcript.refetch()} />
            ) : undefined
          }
        >
          {transcript.isPending || (transcript.isFetching && !transcript.data) ? (
            <View style={styles.reading}>
              <ActivityIndicator size="small" color={colors.textSecondary} />
              <Text style={styles.help}>{`Reading the transcript${st.machine ? ` from ${st.machine}` : ''}`}</Text>
            </View>
          ) : transcript.isError ? (
            <Text style={styles.error} selectable>
              {transcript.error instanceof Error ? transcript.error.message : String(transcript.error)}
            </Text>
          ) : !transcript.data?.available ? (
            <View style={styles.gap}>
              <Text style={styles.help}>{transcript.data?.why}</Text>
              {run.conversation && ['plan', 'report'].includes(step.kind) ? (
                <Pressable onPress={onOpenConversation} accessibilityRole="link" hitSlop={6}>
                  <Text style={styles.link}>Open the conversation</Text>
                </Pressable>
              ) : null}
            </View>
          ) : !logOpen ? (
            <More label="Show transcript" onPress={() => setLogOpen(true)} />
          ) : log.earlier ? (
            <More label={`Show the ${log.earlier} entries before this`} onPress={() => setWhole(true)} />
          ) : t?.dropped ? (
            <Text style={styles.help}>{`The ${t.dropped} oldest entries are left out.`}</Text>
          ) : null}
        </Section>
      ) : null}
    </View>
  )

  return (
    <View style={styles.fill}>
      <SheetHeader
        title={step.name}
        subtitle={`${STEP_KINDS[step.kind] || step.kind} · ${st ? n.note : 'not reached in this run'}`}
        onClose={onClose}
      />
      <FlatList
        style={styles.fill}
        data={logOpen ? log.shown : []}
        keyExtractor={(_, at) => String(at)}
        renderItem={({ item }) => <PartRow part={item} />}
        ItemSeparatorComponent={Separator}
        ListHeaderComponent={header}
        ListFooterComponent={logOpen && transcript.data?.available && t ? <TranscriptEnd data={transcript.data} /> : undefined}
        showsVerticalScrollIndicator={false}
        keyboardShouldPersistTaps="handled"
        initialNumToRender={12}
        windowSize={7}
        contentContainerStyle={styles.list}
      />
    </View>
  )
}

function Facts({ facts }: { facts: StepFact[] }) {
  useColorScheme()
  if (!facts.length) return null
  return (
    <View style={styles.facts}>
      {facts.map((f) => (
        <View key={f.name} style={styles.fact}>
          <Text style={styles.factName}>{f.name}</Text>
          <Text style={[styles.factValue, f.mono && styles.mono]} selectable>
            {f.value}
          </Text>
        </View>
      ))}
    </View>
  )
}

function More({ label, onPress }: { label: string; onPress: () => void }) {
  useColorScheme()
  return (
    <Pressable onPress={onPress} accessibilityRole="button" hitSlop={8}>
      <Text style={styles.link}>{label}</Text>
    </Pressable>
  )
}

function Separator() {
  return <View style={styles.separator} />
}

const PartRow = memo(function PartRow({ part }: { part: TranscriptPart }) {
  useColorScheme()
  const [open, setOpen] = useState(false)
  if (part.kind === 'tools' && part.list.length === 1) return <ToolCall call={part.list[0]} />
  if (part.kind === 'tools') {
    return (
      <View style={styles.tool}>
        <FoldHead open={open} onPress={() => setOpen((o) => !o)} label={`${part.list.length} actions`} />
        {open ? (
          <View style={styles.tools}>
            {part.list.map((call, j) => (
              <ToolCall key={j} call={call} />
            ))}
          </View>
        ) : null}
      </View>
    )
  }
  if (part.kind === 'tool') return <ToolCall call={part} shown />
  if (part.kind === 'prompt') return <Prompt item={part} />
  return <Markdown text={part.text || ''} />
})

function TranscriptEnd({ data }: { data: StepTranscript }) {
  useColorScheme()
  const t = data.transcript
  if (!t) return null
  return (
    <View style={[styles.gap, styles.end]}>
      {t.skipped ? <Text style={styles.help}>{`${t.skipped} ${t.skipped === 1 ? 'line was' : 'lines were'} too long to read, such as large tool output.`}</Text> : null}
      {t.cut ? <Text style={styles.help}>The transcript is over 16 MB, so its end is missing here.</Text> : null}
      <Text style={styles.help}>
        {`Read only, from ${t.files.join(', ')} in `}
        <Text style={styles.mono}>{data.path}</Text>
        {` on ${data.machine}.`}
      </Text>
    </View>
  )
}

function Prompt({ item }: { item: TranscriptItem }) {
  useColorScheme()
  const [open, setOpen] = useState(false)
  return (
    <View style={styles.tool}>
      <FoldHead open={open} onPress={() => setOpen((o) => !o)} label={`Prompt from Yardbell${item.at ? ` · ${clock(item.at)}` : ''}`} />
      {open ? (
        <Text style={[styles.text, styles.prompt]} selectable>
          {item.text}
        </Text>
      ) : null}
    </View>
  )
}

function FoldHead({ open, onPress, label }: { open: boolean; onPress: () => void; label: string }) {
  useColorScheme()
  return (
    <Pressable
      onPress={onPress}
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={{ expanded: open }}
      style={({ pressed }) => [styles.toolHead, pressed && styles.pressed]}
    >
      <DisclosureChevron expanded={open} collapsedDeg={0} expandedDeg={90}>
        <ChevronRight size={13} color={colors.textMuted} strokeWidth={2.2} />
      </DisclosureChevron>
      <Text style={styles.help}>{label}</Text>
    </Pressable>
  )
}

function ToolCall({ call, shown = false }: { call: TranscriptItem; shown?: boolean }) {
  useColorScheme()
  const [open, setOpen] = useState(shown)
  const dot = call.failed ? colors.statusRed : call.result ? colors.statusGreen : colors.textMuted
  return (
    <View style={styles.tool}>
      <Pressable
        onPress={() => setOpen((o) => !o)}
        accessibilityRole="button"
        accessibilityLabel={`${call.name}${call.failed ? ', failed' : ''}`}
        accessibilityState={{ expanded: open }}
        style={({ pressed }) => [styles.toolHead, pressed && styles.pressed]}
      >
        <DisclosureChevron expanded={open} collapsedDeg={0} expandedDeg={90}>
          <ChevronRight size={13} color={colors.textMuted} strokeWidth={2.2} />
        </DisclosureChevron>
        <View style={[styles.toolDot, { backgroundColor: dot }]} />
        <Text style={styles.toolName} numberOfLines={1}>
          {call.name}
        </Text>
        {call.input ? (
          <Text style={[styles.mono, styles.toolInput]} numberOfLines={1}>
            {call.input}
          </Text>
        ) : null}
      </Pressable>
      {open ? (
        call.result ? (
          <ScrollView horizontal style={styles.result} contentContainerStyle={styles.resultContent}>
            <ScrollView nestedScrollEnabled style={styles.resultInner}>
              <Text style={styles.mono} selectable>
                {call.result}
              </Text>
            </ScrollView>
          </ScrollView>
        ) : (
          <Text style={[styles.help, styles.noResult]}>No result was saved.</Text>
        )
      ) : null}
    </View>
  )
}

const styles = themedStyleSheet(() => ({
  fill: { flex: 1 },
  list: { paddingBottom: spacing.xl },
  body: { gap: spacing.lg, paddingTop: spacing.sm, paddingBottom: spacing.sm },
  separator: { height: spacing.sm },
  end: { paddingTop: spacing.sm },
  gap: { gap: spacing.sm },
  facts: { gap: 6, padding: spacing.md, borderRadius: radii.control, backgroundColor: colors.sheetGroup },
  fact: { flexDirection: 'row', gap: spacing.md },
  factName: { width: 92, fontSize: typography.metaSize, lineHeight: 17, color: colors.textMuted },
  factValue: { flex: 1, fontSize: typography.metaSize, lineHeight: 17, color: colors.textPrimary },
  text: { fontSize: 13, lineHeight: 19, color: colors.textPrimary },
  help: { fontSize: typography.metaSize, lineHeight: 17, color: colors.textSecondary },
  warn: { fontSize: typography.metaSize, color: colors.statusAmber },
  error: { fontSize: typography.metaSize, lineHeight: 17, color: colors.statusRed },
  link: { fontSize: typography.metaSize, color: colors.accentBlue, textDecorationLine: 'underline' },
  mono: { fontFamily: typography.monoFamily, fontSize: 11, color: colors.textPrimary },
  reading: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm },
  prompt: { padding: spacing.sm, borderTopWidth: 1, borderTopColor: colors.borderSubtle },
  tools: { gap: spacing.xs, padding: spacing.sm, borderTopWidth: 1, borderTopColor: colors.borderSubtle },
  tool: { borderRadius: radii.tile, borderWidth: 1, borderColor: colors.borderSubtle, overflow: 'hidden' },
  toolHead: { flexDirection: 'row', alignItems: 'center', gap: 6, minHeight: 34, paddingHorizontal: spacing.sm },
  toolDot: { width: 6, height: 6, borderRadius: 3 },
  toolName: { flexShrink: 1, maxWidth: '60%', fontSize: typography.metaSize, fontWeight: '600', color: colors.textPrimary },
  toolInput: { flex: 1, minWidth: 0, color: colors.textMuted },
  result: { maxHeight: 260, borderTopWidth: 1, borderTopColor: colors.borderSubtle },
  resultContent: { padding: spacing.sm },
  resultInner: { maxHeight: 244 },
  noResult: { padding: spacing.sm, borderTopWidth: 1, borderTopColor: colors.borderSubtle },
  pressed: { opacity: feedback.pressedOpacity }
}))
