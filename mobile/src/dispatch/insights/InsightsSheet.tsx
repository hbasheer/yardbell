import { useQuery } from '@tanstack/react-query'
import { ChevronRight, FlaskConical, GitPullRequest, SquareTerminal } from 'lucide-react-native'
import { useRef, useState } from 'react'
import { ActivityIndicator, Linking, Pressable, ScrollView, Text, View } from 'react-native'
import { Markdown } from '../../markdown'
import { Folded } from '../../pipelines/parts'
import type { PairedServer } from '../../servers/store'
import { ActionButton } from '../../ui/ActionButton'
import { BottomDrawer } from '../../ui/BottomDrawer'
import { DisclosureChevron } from '../../ui/DisclosureChevron'
import { SheetHeader } from '../../ui/SheetHeader'
import { colors, feedback, radii, spacing, themedStyleSheet, typography, useColorScheme } from '../../ui/theme'
import { sessionInsights } from '../api'
import type { InsightMark, InsightRequest, Insights } from '../types'
import {
  earlierLabel,
  EMPTY_TITLE,
  emptyBody,
  factsOf,
  fromLine,
  hour,
  leftOf,
  listed,
  NO_REQUEST,
  NOT_READABLE,
  PARTIAL,
  pullWord,
  REQUESTS_SHOWN,
  requestLine,
  seenElse,
  SHARED,
  statusOf,
  SUGGEST_HELP,
  suggestionOf,
  testRuns,
  times,
  toldOf,
  totalsLine,
  whereLine,
  type Suggestion,
  type Told
} from './model'

export type InsightsTarget = { machine: string; name: string }

type Props = {
  server: PairedServer
  target: InsightsTarget | null
  onClose: () => void
  onSuggest: (suggestion: Suggestion) => void
}

const messageOf = (error: unknown) => (error instanceof Error ? error.message : String(error))

export function InsightsSheet({ server, target, onClose, onSuggest }: Props) {
  useColorScheme()
  const [shown, setShown] = useState(target)
  if (target && (target.machine !== shown?.machine || target.name !== shown?.name)) setShown(target)
  return (
    <BottomDrawer visible={target !== null} onClose={onClose} fillAvailable contentScrollable={false}>
      {shown ? <InsightsBody server={server} target={shown} onClose={onClose} onSuggest={onSuggest} /> : null}
    </BottomDrawer>
  )
}

function InsightsBody({ server, target, onClose, onSuggest }: Omit<Props, 'target'> & { target: InsightsTarget }) {
  useColorScheme()
  const [all, setAll] = useState(false)
  const [count, setCount] = useState(REQUESTS_SHOWN)
  const insights = (every: boolean) => ({
    queryKey: ['insights', server.id, target.machine, target.name, every],
    queryFn: () => sessionInsights(server, target.machine, target.name, every),
    gcTime: 0,
    retry: false,
    meta: { serverId: server.id }
  })
  const query = useQuery(insights(false))
  const every = useQuery({ ...insights(true), enabled: all })
  const suggested = useRef(false)
  const data = every.data ?? query.data

  const suggest = () => {
    if (!data || suggested.current) return
    suggested.current = true
    onClose()
    onSuggest(suggestionOf(data))
  }
  const showEarlier = () => {
    if (every.isError) return void every.refetch()
    setAll(true)
    setCount(count + REQUESTS_SHOWN)
  }

  return (
    <View style={styles.fill}>
      <SheetHeader title={target.name} subtitle={data ? statusOf(data) : target.machine} onClose={onClose} />
      <ScrollView style={styles.fill} contentContainerStyle={styles.body} showsVerticalScrollIndicator={false}>
        {query.isError ? (
          <Text style={styles.error} accessibilityRole="alert" selectable>
            {messageOf(query.error)}
          </Text>
        ) : !data ? (
          <View style={styles.loading}>
            <ActivityIndicator color={colors.textSecondary} />
            <Text style={styles.help}>{`Reading ${target.name} on ${target.machine}`}</Text>
          </View>
        ) : (
          <Body data={data} count={count} loading={every.isFetching && !every.data} error={every.error} onEarlier={showEarlier} />
        )}
      </ScrollView>
      <View style={styles.footer}>
        {data ? <Text style={styles.help}>{SUGGEST_HELP}</Text> : null}
        <View style={styles.buttons}>
          <ActionButton label="Close" variant="ghost" onPress={onClose} />
          {data ? <ActionButton label="Suggest a better prompt" onPress={suggest} /> : null}
        </View>
      </View>
    </View>
  )
}

type Earlier = { count: number; loading: boolean; error: unknown; onEarlier: () => void }

function Body({ data, ...earlier }: { data: Insights } & Earlier) {
  useColorScheme()
  const t = data.timeline
  const totals = t ? totalsLine(t) : ''
  const pull = data.pull
  return (
    <View style={styles.gap}>
      <Text style={styles.small}>{whereLine(data)}</Text>
      {pull ? (
        <Pressable onPress={() => void Linking.openURL(pull.url).catch(() => {})} accessibilityRole="link" style={styles.pull}>
          <GitPullRequest size={14} color={colors.textMuted} strokeWidth={2} />
          <Text style={styles.pullText} numberOfLines={1}>{`#${pull.number} ${pull.title}`}</Text>
          <Text style={styles.pullWord}>{pullWord(pull)}</Text>
        </Pressable>
      ) : null}
      {totals ? <Text style={styles.text}>{totals}</Text> : null}
      {data.requests ? (
        <Requests data={data} requests={data.requests} {...earlier} />
      ) : t || data.work?.screen ? (
        <Terminal data={data} />
      ) : (
        <View style={styles.empty}>
          <Text style={styles.heading}>{EMPTY_TITLE}</Text>
          <Text style={styles.help}>{emptyBody(data.machine)}</Text>
        </View>
      )}
      <Details data={data} />
    </View>
  )
}

function Requests({ data, requests, count, loading, error, onEarlier }: { data: Insights; requests: InsightRequest[] } & Earlier) {
  useColorScheme()
  const left = Math.max(leftOf(data, count), data.older)
  if (!requests.length) return <Text style={styles.help}>{NO_REQUEST}</Text>
  return (
    <View>
      {data.work?.shared ? <Text style={[styles.help, styles.warnText]}>{SHARED}</Text> : null}
      {listed(requests, count).map(({ request, day }) => (
        <View key={request.at}>
          {day ? <Text style={styles.day}>{day}</Text> : null}
          <Request request={request} told={toldOf(request, data.activity)} />
        </View>
      ))}
      {error ? <Text style={[styles.error, styles.earlier]}>{messageOf(error)}</Text> : null}
      {left > 0 ? (
        <Pressable onPress={onEarlier} disabled={loading} accessibilityRole="button" hitSlop={6} style={styles.earlier}>
          <Text style={styles.link}>{loading ? 'Reading earlier requests…' : earlierLabel(left)}</Text>
        </Pressable>
      ) : data.work?.partial ? (
        <Text style={[styles.small, styles.earlier]}>{PARTIAL}</Text>
      ) : null}
    </View>
  )
}

const toneOf = (tone: Told['tone']) =>
  tone === 'warn' ? colors.statusAmber : tone === 'ok' ? colors.statusGreen : tone === 'muted' ? colors.textMuted : colors.textSecondary

function Request({ request, told }: { request: InsightRequest; told: Told }) {
  useColorScheme()
  const [open, setOpen] = useState(false)
  const line = requestLine(request)
  return (
    <View style={styles.request}>
      <Pressable onPress={() => setOpen(!open)} accessibilityRole="button" accessibilityState={{ expanded: open }} style={({ pressed }) => [styles.row, pressed && styles.pressed]}>
        <Text style={styles.time} numberOfLines={1}>
          {hour(request.at)}
        </Text>
        <View style={styles.words}>
          <Text style={styles.asked} numberOfLines={open ? undefined : 2}>
            {request.asked.join('\n')}
          </Text>
          {open ? null : (
            <Text style={[styles.told, { color: toneOf(told.tone) }]} numberOfLines={2}>
              {told.text}
            </Text>
          )}
          {line ? <Text style={styles.small}>{line}</Text> : null}
        </View>
        <DisclosureChevron expanded={open} collapsedDeg={0} expandedDeg={90}>
          <ChevronRight size={14} color={colors.textMuted} strokeWidth={2.2} />
        </DisclosureChevron>
      </Pressable>
      {open ? <Opened request={request} told={told} /> : null}
    </View>
  )
}

function Opened({ request, told }: { request: InsightRequest; told: Told }) {
  useColorScheme()
  return (
    <View style={styles.opened}>
      {request.answer ? <Markdown text={request.answer} /> : null}
      {request.question ? (
        <Section title={request.open ? 'It asks you' : 'It asked'}>
          <Markdown text={request.question} />
        </Section>
      ) : null}
      {!request.question && (request.open || !request.answer) ? <Text style={[styles.told, { color: toneOf(told.tone) }]}>{told.text}</Text> : null}
      {request.files.length > 0 ? (
        <Section title="Files">
          {request.files.map((file) => (
            <Text key={file} style={styles.path} selectable>
              {file}
            </Text>
          ))}
        </Section>
      ) : null}
      {request.news.length > 0 ? (
        <Section title="Tests and pull requests">
          {request.news.map((run, i) => (
            <Run key={i} run={run} />
          ))}
        </Section>
      ) : null}
      {request.did.length > 0 ? (
        <Section title="Steps">
          {request.more > 0 ? <Text style={styles.small}>{`${times(request.more, 'older step')} not shown.`}</Text> : null}
          {request.did.map((step, i) => (
            <Text key={i} style={styles.step} selectable>
              {step.what}
            </Text>
          ))}
        </Section>
      ) : null}
    </View>
  )
}

function Terminal({ data }: { data: Insights }) {
  useColorScheme()
  const tests = testRuns(data)
  return (
    <>
      {tests.length > 0 ? (
        <Section title="Test runs">
          {tests.map((run, i) => (
            <Run key={i} run={run} />
          ))}
        </Section>
      ) : null}
      <Section title="End of its terminal" note={NOT_READABLE}>
        <Screen data={data} />
      </Section>
    </>
  )
}

function Screen({ data }: { data: Insights }) {
  useColorScheme()
  if (data.work?.screen) return <Mono text={data.work.screen} />
  return <Text style={styles.help}>{data.scrollback_error ? `Could not read the terminal: ${data.scrollback_error}` : 'Yardbell cannot show the terminal of this session.'}</Text>
}

function Details({ data }: { data: Insights }) {
  useColorScheme()
  const t = data.timeline
  const seen = data.requests ? [] : seenElse(data)
  return (
    <Folded title="Details">
      <View style={styles.gap}>
        <View style={styles.facts}>
          {factsOf(data).map((fact) => (
            <View key={fact.name} style={fact.name === 'Title' ? styles.wide : styles.fact}>
              <Text style={styles.factName}>{fact.name}</Text>
              <Text style={styles.factValue} selectable>
                {fact.value}
              </Text>
            </View>
          ))}
        </View>
        {t && !t.started ? <Text style={styles.help}>It was already running when Yardbell started watching it, so the times count from then.</Text> : null}
        {data.task || data.from ? (
          <Section title="Task" note={data.task ? 'The prompt this session started with.' : undefined}>
            {data.task ? <Mono text={data.task} wraps /> : null}
            {data.from ? <Text style={styles.help}>{fromLine(data.from)}</Text> : null}
          </Section>
        ) : null}
        {seen.length > 0 ? (
          <Section title="What else Yardbell saw" note="Newest first. Those without a time are from before Yardbell watched it.">
            {seen.map((run, i) => (
              <Run key={i} run={run} />
            ))}
          </Section>
        ) : null}
        {data.requests && (data.work?.screen || data.scrollback_error) ? (
          <Section title="End of its terminal">
            <Screen data={data} />
          </Section>
        ) : null}
      </View>
    </Folded>
  )
}

function Section({ title, note, children }: { title: string; note?: string; children: React.ReactNode }) {
  useColorScheme()
  return (
    <View style={styles.section}>
      <Text style={styles.heading} accessibilityRole="header">
        {title}
      </Text>
      {note ? <Text style={styles.small}>{note}</Text> : null}
      {children}
    </View>
  )
}

function Mono({ text, wraps = false }: { text: string; wraps?: boolean }) {
  useColorScheme()
  const shown = (
    <Text style={styles.monoText} selectable>
      {text}
    </Text>
  )
  return (
    <ScrollView style={styles.mono} nestedScrollEnabled>
      {wraps ? (
        shown
      ) : (
        <ScrollView horizontal nestedScrollEnabled showsHorizontalScrollIndicator={false}>
          {shown}
        </ScrollView>
      )}
    </ScrollView>
  )
}

function Run({ run }: { run: Omit<InsightMark, 'at'> & { at?: string } }) {
  useColorScheme()
  const Icon = run.kind === 'pull' ? GitPullRequest : run.kind === 'test' ? FlaskConical : SquareTerminal
  return (
    <View style={styles.run}>
      <Text style={styles.time} numberOfLines={1}>
        {run.at ? hour(run.at) : ''}
      </Text>
      <Icon size={13} color={colors.textMuted} strokeWidth={2} />
      <Text style={[styles.runText, run.kind !== 'pull' && styles.runMono]} numberOfLines={2}>
        {run.text}
      </Text>
      {run.ok === true ? <Text style={[styles.result, styles.okText]}>Passed</Text> : null}
      {run.ok === false ? <Text style={[styles.result, styles.badText]}>Failed</Text> : null}
    </View>
  )
}

const styles = themedStyleSheet(() => ({
  fill: { flex: 1 },
  body: { paddingTop: spacing.sm, paddingBottom: spacing.xl },
  gap: { gap: spacing.lg },
  loading: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm, paddingVertical: spacing.lg },
  help: { fontSize: 12, lineHeight: 17, color: colors.textSecondary },
  small: { fontSize: 12, lineHeight: 17, color: colors.textMuted },
  error: { fontSize: 13, lineHeight: 19, color: colors.statusRed },
  text: { fontSize: 13, lineHeight: 19, color: colors.textPrimary },
  link: { fontSize: 13, fontWeight: '600', color: colors.accentBlue },
  okText: { color: colors.statusGreen },
  warnText: { color: colors.statusAmber },
  badText: { color: colors.statusRed },
  facts: { flexDirection: 'row', flexWrap: 'wrap', rowGap: spacing.sm, columnGap: spacing.lg },
  fact: { width: '45%' },
  wide: { width: '100%' },
  factName: { fontSize: 11, color: colors.textMuted },
  factValue: { fontSize: 13, color: colors.textPrimary },
  pull: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm, padding: spacing.md, borderRadius: radii.control, borderWidth: 1, borderColor: colors.borderSubtle },
  pullText: { flex: 1, fontSize: 13, color: colors.textPrimary },
  pullWord: { fontSize: 11, fontWeight: '600', color: colors.textSecondary },
  section: { gap: spacing.xs },
  heading: { fontSize: 13, fontWeight: '600', color: colors.textPrimary },
  day: { paddingTop: spacing.md, paddingBottom: spacing.xs, fontSize: 12, fontWeight: '600', color: colors.textSecondary },
  request: { borderTopWidth: 1, borderTopColor: colors.borderSubtle },
  row: { flexDirection: 'row', gap: spacing.sm, paddingVertical: spacing.md },
  pressed: { opacity: feedback.pressedOpacity },
  words: { flex: 1, minWidth: 0, gap: 2 },
  asked: { fontSize: 14, lineHeight: 20, fontWeight: '600', color: colors.textPrimary },
  told: { fontSize: 13, lineHeight: 19 },
  time: { minWidth: 52, fontSize: 12, lineHeight: 20, color: colors.textMuted, fontVariant: ['tabular-nums'] },
  opened: { gap: spacing.md, paddingBottom: spacing.lg },
  path: { fontFamily: typography.monoFamily, fontSize: 12, lineHeight: 18, color: colors.textPrimary },
  step: { fontSize: 12, lineHeight: 18, color: colors.textSecondary },
  earlier: { paddingVertical: spacing.md },
  run: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm, paddingVertical: 2 },
  runText: { flex: 1, fontSize: 12, color: colors.textPrimary },
  runMono: { fontFamily: typography.monoFamily, fontSize: 11.5 },
  result: { fontSize: 11, fontWeight: '600' },
  empty: { padding: spacing.lg, gap: spacing.xs, borderRadius: radii.control, borderWidth: 1, borderStyle: 'dashed', borderColor: colors.borderSubtle },
  mono: { maxHeight: 220, padding: spacing.md, borderRadius: radii.control, backgroundColor: colors.sheetGroup },
  monoText: { fontFamily: typography.monoFamily, fontSize: 12, lineHeight: 17, color: colors.textPrimary },
  footer: { gap: spacing.sm, paddingTop: spacing.sm, borderTopWidth: 1, borderTopColor: colors.borderSubtle },
  buttons: { flexDirection: 'row', justifyContent: 'flex-end', gap: spacing.sm }
}))
