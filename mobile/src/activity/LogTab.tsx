import { useQuery } from '@tanstack/react-query'
import { useRouter } from 'expo-router'
import { useEffect, useMemo, useState } from 'react'
import { Linking, Pressable, RefreshControl, ScrollView, Text, View } from 'react-native'
import { routeIfSignedOut } from '../api/signedOut'
import { HomeSectionHeading } from '../home/HomeSectionHeading'
import type { PairedServer } from '../servers/store'
import type { StateView as ServerStateView } from '../state/types'
import { ListGroup } from '../ui/ListGroup'
import { LoadErrorState, NoMatchState, StateView } from '../ui/StateView'
import { colors, feedback, spacing, themedStyleSheet, typography, useColorScheme } from '../ui/theme'
import { readLog } from './api'
import { byDay, dayName, details, logQuery, refreshed, targetOf, timeOf, withOlder, type Entry, type Filter, type LogPage } from './model'

const REFRESH_MS = 15000

const messageOf = (error: unknown) => (error instanceof Error ? error.message : 'Could not read the log.')

type Props = {
  server: PairedServer
  state: ServerStateView | undefined
  filter: Filter
  onClear: () => void
  poll: boolean
  bottom: number
}

export function LogTab({ server, state, filter, onClear, poll, bottom }: Props) {
  useColorScheme()
  const router = useRouter()
  const asked = logQuery(filter)
  const [page, setPage] = useState<LogPage | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [pulling, setPulling] = useState(false)
  const newest = useQuery({
    queryKey: ['activity', server.id, 'log', asked],
    queryFn: () => readLog(server, filter),
    refetchInterval: poll ? REFRESH_MS : false,
    refetchOnWindowFocus: false,
    retry: 1,
    meta: { serverId: server.id }
  })
  useEffect(() => {
    setPage(null)
    setProblem(null)
  }, [asked])
  useEffect(() => {
    const fresh = newest.data
    if (fresh) setPage((old) => refreshed(old, fresh))
  }, [newest.data])

  const live = useMemo(() => new Set((state?.sessions ?? []).flatMap((s) => (s.tmux ? [`${s.machine}/${s.tmux}`] : []))), [state])
  const shown = page ?? newest.data ?? null

  const more = async () => {
    if (!shown?.cursor) return
    setBusy(true)
    setProblem(null)
    try {
      const next = await readLog(server, filter, shown.cursor)
      setPage(withOlder(shown, next))
    } catch (error) {
      if (!routeIfSignedOut(error, server.id)) setProblem(messageOf(error))
    }
    setBusy(false)
  }
  const pull = async () => {
    setPulling(true)
    await newest.refetch().catch(() => {})
    setPulling(false)
  }
  const open = (entry: Entry) => {
    const to = targetOf(server.id, entry, live)
    if (to?.kind === 'screen') router.push(to.href as never)
    if (to?.kind === 'web') Linking.openURL(to.url).catch(() => setProblem(`Could not open ${to.url}`))
  }

  if (!shown && newest.isPending) return <StateView loading title="Reading the log" />
  if (!shown) return <LoadErrorState message={messageOf(newest.error)} onRetry={() => void newest.refetch()} />
  if (shown.entries.length === 0 && asked !== '' && asked !== 'all=1') return <NoMatchState message="No entry matches these filters." onClear={onClear} />
  if (shown.entries.length === 0)
    return <StateView title="Nothing logged yet" message="From now on this keeps what Yardbell does and what you decide: sessions, runs, approvals, merges and changed settings." />

  const now = new Date()
  return (
    <ScrollView
      style={styles.fill}
      contentContainerStyle={[styles.content, { paddingBottom: bottom }]}
      keyboardShouldPersistTaps="handled"
      keyboardDismissMode="on-drag"
      refreshControl={
        <RefreshControl
          refreshing={pulling}
          onRefresh={() => void pull()}
          tintColor={colors.textSecondary}
          colors={[colors.textSecondary]}
          progressBackgroundColor={colors.bgRaised}
        />
      }
    >
      {shown.problem ? (
        <Text style={styles.problem} accessibilityRole="alert">
          {`The log can't be written on ${server.machine}: ${shown.problem.why}. What happens now is added when it works again.`}
        </Text>
      ) : null}
      {newest.isError ? <Text style={styles.problem}>{`Not updating: ${messageOf(newest.error)}`}</Text> : null}
      {byDay(shown.entries, (entry) => entry.at).map(([day, entries], index) => (
        <View key={day}>
          <HomeSectionHeading title={dayName(day, now)} first={index === 0} />
          <ListGroup surface="page">
            {entries.map((entry) => (
              <EntryRow key={entry.id} entry={entry} opens={targetOf(server.id, entry, live) !== null} onOpen={() => open(entry)} />
            ))}
          </ListGroup>
        </View>
      ))}
      {problem ? (
        <Text style={styles.problem} accessibilityRole="alert">
          {problem}
        </Text>
      ) : null}
      {shown.cursor ? (
        <Pressable onPress={() => void more()} disabled={busy} accessibilityRole="button" style={({ pressed }) => [styles.more, pressed && styles.pressed]}>
          <Text style={styles.moreText}>{busy ? 'Reading…' : 'Show older'}</Text>
        </Pressable>
      ) : null}
    </ScrollView>
  )
}

const failed = (what: string) => /\.(failed|merge_failed|gave_up|gap)$/.test(what)

function EntryRow({ entry, opens, onOpen }: { entry: Entry; opens: boolean; onOpen: () => void }) {
  useColorScheme()
  return (
    <Pressable
      onPress={onOpen}
      disabled={!opens}
      accessibilityRole={opens ? 'button' : undefined}
      accessibilityLabel={`${timeOf(entry.at)}, ${entry.text}, ${details(entry)}`}
      style={({ pressed }) => [styles.row, pressed && styles.pressed]}
    >
      <Text style={styles.time}>{timeOf(entry.at)}</Text>
      <View style={styles.main}>
        <Text style={[styles.text, failed(entry.what) && styles.failed]}>
          {entry.text}
          {entry.count > 1 ? <Text style={styles.count}>{`  ${entry.count} times`}</Text> : null}
        </Text>
        {entry.outside ? (
          <Text style={styles.outside} numberOfLines={2}>
            {entry.outside}
          </Text>
        ) : null}
        <Text style={styles.details}>{details(entry)}</Text>
      </View>
    </Pressable>
  )
}

const styles = themedStyleSheet(() => ({
  fill: { flex: 1 },
  content: { paddingHorizontal: spacing.lg, paddingTop: spacing.sm },
  row: { flexDirection: 'row', alignItems: 'flex-start', gap: spacing.md, paddingHorizontal: spacing.lg, paddingVertical: spacing.md },
  pressed: { opacity: feedback.pressedOpacity },
  time: { width: 38, paddingTop: 2, fontSize: typography.metaSize, color: colors.textMuted, fontVariant: ['tabular-nums'] },
  main: { flex: 1, minWidth: 0, gap: 3 },
  text: { fontSize: 14, lineHeight: 20, color: colors.textPrimary },
  failed: { color: colors.statusRed },
  count: { fontSize: typography.metaSize, color: colors.textMuted },
  outside: { fontSize: 13, lineHeight: 18, color: colors.textSecondary },
  details: { fontSize: typography.metaSize, lineHeight: 17, color: colors.textMuted },
  problem: { marginTop: spacing.sm, paddingHorizontal: spacing.xs, fontSize: 13, lineHeight: 18, color: colors.statusAmber },
  more: { alignSelf: 'center', minHeight: 44, justifyContent: 'center', paddingHorizontal: spacing.lg, marginTop: spacing.md },
  moreText: { fontSize: 14, fontWeight: '600', color: colors.accentBlue }
}))
