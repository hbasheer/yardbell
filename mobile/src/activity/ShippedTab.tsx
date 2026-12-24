import { useQuery } from '@tanstack/react-query'
import * as Clipboard from 'expo-clipboard'
import { Fragment, useEffect, useRef, useState } from 'react'
import { Linking, Pressable, Text, View } from 'react-native'
import { routeIfSignedOut } from '../api/signedOut'
import { StepsLine } from '../deploy-steps/DeploySteps'
import { shippedSteps } from '../deploy-steps/model'
import { HomeSectionHeading } from '../home/HomeSectionHeading'
import type { PairedServer } from '../servers/store'
import { ListGroup } from '../ui/ListGroup'
import { LoadErrorState, NoMatchState, StateView } from '../ui/StateView'
import { colors, feedback, spacing, themedStyleSheet, typography, useColorScheme } from '../ui/theme'
import { readShipped } from './api'
import { byDay, byRepo, dayName, emptyWeek, pullRef, shippedAgain, shippedOlder, shippedQuery, shippedText, type Merged, type Shipped, type ShippedFilter } from './model'
import { Clock, messageOf, Problem, ShowOlder, TabScroll } from './parts'

const REFRESH_MS = 60000
const COPIED_MS = 2000
const WEEK = 'week'

type Props = {
  server: PairedServer
  filter: ShippedFilter
  onClear: () => void
  onRepos: (repos: string[]) => void
  poll: boolean
  bottom: number
}

export function ShippedTab({ server, filter, onClear, onRepos, poll, bottom }: Props) {
  useColorScheme()
  const asked = shippedQuery(filter)
  const current = useRef(asked)
  current.current = asked
  const [pages, setPages] = useState<Shipped[]>([])
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [copied, setCopied] = useState('')
  const newest = useQuery({
    queryKey: ['activity', server.id, 'shipped', asked],
    queryFn: () => readShipped(server, filter),
    refetchInterval: poll ? REFRESH_MS : false,
    refetchOnWindowFocus: false,
    retry: 1,
    meta: { serverId: server.id }
  })
  useEffect(() => {
    setPages([])
    setProblem(null)
  }, [asked])
  useEffect(() => {
    const fresh = newest.data
    if (!fresh) return
    setPages((old) => shippedAgain(old, fresh))
    if (fresh.repos) onRepos(fresh.repos)
  }, [newest.data, onRepos])
  useEffect(() => {
    const later = setTimeout(() => setCopied(''), COPIED_MS)
    return () => clearTimeout(later)
  }, [copied])

  const shown = pages.length > 0 || !newest.data ? pages : [newest.data]
  const last = shown[shown.length - 1]
  const older = last?.older
  const now = new Date()

  const more = async () => {
    if (!older) return
    setBusy(true)
    setProblem(null)
    try {
      const next = await readShipped(server, filter, older)
      if (asked !== current.current) return
      if (next.delete_number === last?.delete_number) setPages((old) => shippedOlder(old, older, next))
      else {
        setPages([])
        // A refetch that answers what the poll already brought keeps the same data, so the effect on it never runs.
        const { data } = await newest.refetch()
        setPages(data ? [data] : [])
      }
    } catch (error) {
      if (asked === current.current && !routeIfSignedOut(error, server.id)) setProblem(messageOf(error))
    } finally {
      setBusy(false)
    }
  }
  const copy = (key: string, pulls: Merged[]) => {
    Clipboard.setStringAsync(shippedText(pulls, now))
      .then(() => setCopied(key))
      .catch(() => setProblem('Could not copy the text.'))
  }
  const copyLink = (key: string, label: string, pulls: Merged[]) => ({ label: copied === key ? 'Copied' : label, onPress: () => copy(key, pulls) })
  const copyWeek = copyLink(WEEK, 'Copy 7 days', shown[0]?.pulls ?? [])
  const open = (url: string) => Linking.openURL(url).catch(() => setProblem(`Could not open ${url}`))

  if (shown.length === 0 && newest.isPending) return <StateView loading title="Reading what shipped" />
  if (shown.length === 0) return <LoadErrorState message={messageOf(newest.error)} onRetry={() => void newest.refetch()} />
  const week = shown[0].pulls
  const filtering = asked !== ''
  const empty = shown.every((page) => page.pulls.length === 0)
  if (empty && !older && filtering) return <NoMatchState message="Nothing shipped matches these filters." onClear={onClear} />
  if (empty && !older)
    return <StateView title="Nothing merged in the last 7 days" message="Pull and merge requests of your sessions and runs are listed here once they are merged." />

  return (
    <TabScroll bottom={bottom} refresh={newest.refetch}>
      <Problem text={newest.isError ? `Not updating: ${messageOf(newest.error)}` : null} />
      <View style={styles.week}>
        <Text style={styles.weekText}>{week.length > 0 ? `${week.length} merged in the last 7 days` : emptyWeek(filtering, true)}</Text>
        {week.length > 0 ? (
          <Pressable accessibilityRole="button" onPress={copyWeek.onPress} hitSlop={8}>
            <Text style={styles.link}>{copyWeek.label}</Text>
          </Pressable>
        ) : null}
      </View>
      {shown.map((page, n) => (
        <Fragment key={n}>
          {n > 0 && page.pulls.length === 0 ? <Text style={styles.none}>{emptyWeek(filtering, false)}</Text> : null}
          {byDay(page.pulls, (pull) => pull.merged).map(([day, ofDay], index) => (
            <View key={day}>
              <HomeSectionHeading title={dayName(day, now)} first={n === 0 && index === 0} link={copyLink(`${n}:${day}`, 'Copy', ofDay)} />
              <View style={styles.repos}>
                {byRepo(ofDay).map(([repo, ofRepo]) => (
                  <View key={repo}>
                    <Text style={styles.repo}>{repo}</Text>
                    <ListGroup surface="page">
                      {ofRepo.map((pull) => (
                        <PullRow key={pull.url} server={server} pull={pull} onOpen={() => void open(pull.url)} onChange={() => void newest.refetch()} />
                      ))}
                    </ListGroup>
                  </View>
                ))}
              </View>
            </View>
          ))}
        </Fragment>
      ))}
      <Problem text={problem} />
      {older ? <ShowOlder busy={busy} onPress={() => void more()} /> : null}
    </TabScroll>
  )
}

function PullRow({ server, pull, onOpen, onChange }: { server: PairedServer; pull: Merged; onOpen: () => void; onChange: () => void }) {
  useColorScheme()
  return (
    <Pressable onPress={onOpen} accessibilityRole="link" style={({ pressed }) => [styles.row, pressed && styles.pressed]}>
      <Clock at={pull.merged} />
      <View style={styles.main}>
        <Text style={styles.title}>
          <Text style={styles.number}>{pullRef(pull)}</Text>
          {` ${pull.title ?? ''}`}
        </Text>
        {pull.says ? <Text style={styles.says}>{pull.says}</Text> : null}
        {pull.release ? <Text style={styles.live}>{`Live in ${pull.release}`}</Text> : null}
        {pull.deploy_steps ? <StepsLine server={server} list={pull.deploy_steps.list} text={shippedSteps(pull.deploy_steps)} onChange={onChange} /> : null}
      </View>
    </Pressable>
  )
}

const styles = themedStyleSheet(() => ({
  week: { flexDirection: 'row', alignItems: 'baseline', justifyContent: 'space-between', gap: spacing.md, paddingHorizontal: spacing.xs, paddingVertical: spacing.sm },
  weekText: { flexShrink: 1, fontSize: 13, color: colors.textSecondary },
  none: { marginTop: spacing.lg, paddingHorizontal: spacing.xs, fontSize: 13, color: colors.textMuted },
  link: { fontSize: 14, fontWeight: '500', color: colors.accentBlue },
  repos: { gap: spacing.md },
  repo: { paddingHorizontal: spacing.xs, marginBottom: 6, fontSize: typography.metaSize, color: colors.textSecondary },
  row: { flexDirection: 'row', alignItems: 'flex-start', gap: spacing.md, paddingHorizontal: spacing.lg, paddingVertical: spacing.md },
  pressed: { opacity: feedback.pressedOpacity },
  main: { flex: 1, minWidth: 0, gap: 3 },
  title: { fontSize: 14, lineHeight: 20, color: colors.textPrimary },
  number: { color: colors.textMuted, fontVariant: ['tabular-nums'] },
  says: { fontSize: 13, lineHeight: 18, color: colors.textSecondary },
  live: { fontSize: typography.metaSize, lineHeight: 17, color: colors.statusGreen }
}))
