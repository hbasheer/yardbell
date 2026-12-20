import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Text, View } from 'react-native'
import { HomeSectionHeading } from '../home/HomeSectionHeading'
import { Segmented } from '../inbox/Segmented'
import type { PairedServer } from '../servers/store'
import { ListGroup } from '../ui/ListGroup'
import { LoadErrorState, StateView } from '../ui/StateView'
import { colors, radii, spacing, themedStyleSheet, typography, useColorScheme } from '../ui/theme'
import { readNumbers } from './api'
import { onDay, type Days, type Share } from './model'
import { messageOf, Problem, TabScroll } from './parts'

const REFRESH_MS = 60000
const PERIODS: { id: Days; label: string }[] = [
  { id: '7', label: '7 days' },
  { id: '30', label: '30 days' }
]

export function NumbersTab({ server, poll, bottom }: { server: PairedServer; poll: boolean; bottom: number }) {
  useColorScheme()
  const [days, setDays] = useState<Days>('30')
  const read = useQuery({
    queryKey: ['activity', server.id, 'numbers', days],
    queryFn: () => readNumbers(server, days),
    refetchInterval: poll ? REFRESH_MS : false,
    refetchOnWindowFocus: false,
    retry: 1,
    meta: { serverId: server.id }
  })
  const r = read.data
  if (!r && read.isError) return <LoadErrorState message={messageOf(read.error)} onRetry={() => void read.refetch()} />
  const nothing = r && r.numbers.length + r.approvals.length + r.followups.length === 0
  return (
    <TabScroll bottom={bottom} refresh={read.refetch}>
      <View style={styles.period}>
        <Segmented segments={PERIODS} value={days} onChange={setDays} />
      </View>
      <Problem text={read.isError ? `Not updating: ${messageOf(read.error)}` : null} />
      {!r ? <StateView loading title="Counting" /> : null}
      {nothing ? <StateView title="Not enough yet" message="Numbers appear as work is approved, merged or sent back. They are counted from the log." /> : null}
      {r && r.numbers.length > 0 ? (
        <View style={styles.figures}>
          {r.numbers.map((n) => (
            <View key={n.id} style={styles.figure}>
              <Text style={styles.value}>{n.value}</Text>
              <Text style={styles.label}>{n.label}</Text>
              {n.detail ? <Text style={styles.detail}>{n.detail}</Text> : null}
            </View>
          ))}
        </View>
      ) : null}
      {r && !nothing ? (
        <>
          <HomeSectionHeading title="Suggestions from the last 30 days" />
          {r.suggestions.length === 0 ? (
            <Text style={styles.none}>None. One appears when those days show something worth changing.</Text>
          ) : (
            <ListGroup surface="page">
              {r.suggestions.map((s) => (
                <View key={s.id} style={styles.suggestion}>
                  <Text style={styles.text}>{s.text}</Text>
                  <Text style={styles.detail}>{`In the web app: ${s.setting}`}</Text>
                </View>
              ))}
            </ListGroup>
          )}
          <Shares title="How you approved" shares={r.approvals} />
          <Shares title="What became of follow-ups" shares={r.followups} />
        </>
      ) : null}
      {r?.begins ? <Text style={styles.begins}>{`The log began ${onDay(r.begins, new Date())}.`}</Text> : null}
    </TabScroll>
  )
}

function Shares({ title, shares }: { title: string; shares: Share[] }) {
  useColorScheme()
  if (shares.length === 0) return null
  const all = shares.reduce((sum, share) => sum + share.count, 0)
  return (
    <>
      <HomeSectionHeading title={title} />
      <ListGroup surface="page">
        {shares.map((share) => (
          <View key={share.label} style={styles.share} accessible accessibilityLabel={`${share.label}: ${share.count} of ${all}`}>
            <Text style={styles.shareLabel}>{share.label}</Text>
            <View style={styles.track}>
              <View style={[styles.bar, { width: `${(100 * share.count) / all}%` }]} />
            </View>
            <Text style={styles.count}>{share.count}</Text>
          </View>
        ))}
      </ListGroup>
    </>
  )
}

const styles = themedStyleSheet(() => ({
  period: { marginHorizontal: -spacing.lg, marginBottom: spacing.md },
  figures: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm },
  figure: {
    flexGrow: 1,
    flexBasis: '45%',
    gap: 2,
    padding: spacing.md,
    borderRadius: radii.control,
    backgroundColor: colors.bgPanel
  },
  value: { fontSize: 24, lineHeight: 30, fontWeight: '600', color: colors.textPrimary, fontVariant: ['tabular-nums'] },
  label: { fontSize: 13, lineHeight: 18, color: colors.textPrimary },
  detail: { fontSize: typography.metaSize, lineHeight: 17, color: colors.textMuted },
  none: { paddingHorizontal: spacing.xs, fontSize: 13, lineHeight: 18, color: colors.textSecondary },
  suggestion: { gap: 4, paddingHorizontal: spacing.lg, paddingVertical: spacing.md },
  text: { fontSize: 14, lineHeight: 20, color: colors.textPrimary },
  share: { flexDirection: 'row', alignItems: 'center', gap: spacing.md, minHeight: 44, paddingHorizontal: spacing.lg },
  shareLabel: { flex: 1, fontSize: 14, color: colors.textPrimary },
  track: { width: 88, height: 6, borderRadius: 3, overflow: 'hidden', backgroundColor: colors.sheetGroup },
  bar: { height: 6, borderRadius: 3, backgroundColor: colors.textSecondary },
  count: { minWidth: 22, textAlign: 'right', fontSize: 14, color: colors.textPrimary, fontVariant: ['tabular-nums'] },
  begins: { marginTop: spacing.lg, paddingHorizontal: spacing.xs, fontSize: typography.metaSize, color: colors.textMuted }
}))
