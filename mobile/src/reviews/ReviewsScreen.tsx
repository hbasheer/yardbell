import { useQuery } from '@tanstack/react-query'
import { useIsFocused, useRouter } from 'expo-router'
import { ChevronDown, ChevronLeft, ExternalLink, SquareTerminal } from 'lucide-react-native'
import { useRef, useState } from 'react'
import { Linking, Pressable, Text, View, type HostInstance, type ScrollViewInstance } from 'react-native'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { pullRef } from '../activity/model'
import { messageOf, Problem, TabScroll } from '../activity/parts'
import { routeIfSignedOut } from '../api/signedOut'
import { Findings, Verdict } from '../dispatch/cards/ReviewCard'
import { Buttons, CardButton, DeleteButton, Fold, NoteLine, toneColor } from '../dispatch/cards/parts'
import { verdictBox } from '../dispatch/cards/model'
import type { PairedServer } from '../servers/store'
import { clock } from '../steps/model'
import { ConfirmModal } from '../ui/ConfirmModal'
import { ListGroup } from '../ui/ListGroup'
import { NavBar } from '../ui/NavBar'
import { NavBarButton } from '../ui/NavBarButton'
import { LoadErrorState, StateView } from '../ui/StateView'
import { colors, feedback, spacing, themedStyleSheet, typography, useColorScheme } from '../ui/theme'
import { useAppActive } from '../ui/useAppActive'
import { askReview, cancelReview, deleteReviews, fixFindings, readReviews } from './api'
import { arranged, asEvent, firstPicks, isOpen, keyOf, nameOf, needYou, readBy, sentWords, standing, subtitleOf, type Review, type Row } from './model'

const REFRESH_MS = 4000

type Act = (work: () => Promise<unknown>) => Promise<void>

export function ReviewsScreen({ server, multipleServers, asked }: { server: PairedServer; multipleServers: boolean; asked: string }) {
  useColorScheme()
  const router = useRouter()
  const insets = useSafeAreaInsets()
  const focused = useIsFocused()
  const appActive = useAppActive()
  const scroll = useRef<ScrollViewInstance>(null)
  const shown = useRef(false)
  const [toggled, setToggled] = useState<Record<string, boolean>>({})
  const list = useQuery({
    queryKey: ['reviews', server.id],
    queryFn: () => readReviews(server),
    refetchInterval: focused && appActive ? REFRESH_MS : false,
    retry: 1,
    meta: { serverId: server.id }
  })
  const rows = list.data?.rows ?? []
  const { here, resting } = arranged(rows)
  const waiting = needYou(here)
  const named = (row: Row) => Boolean(asked) && row.reviews.some((r) => r.id === asked)

  const showOnce = (view: HostInstance | null) => {
    if (!view || shown.current) return
    shown.current = true
    requestAnimationFrame(() => {
      const inside = scroll.current?.getInnerViewRef?.()
      if (inside) view.measureLayout(inside, (_x, y) => scroll.current?.scrollTo({ y: Math.max(0, y - spacing.sm), animated: false }))
    })
  }

  const draw = (group: Row[]) => (
    <ListGroup surface="page">
      {group.map((row) => {
        const key = keyOf(row)
        const open = toggled[key] ?? named(row)
        return (
          <Branch
            key={key}
            row={row}
            server={server}
            open={open}
            stopped={list.data?.stopped ?? false}
            onToggle={() => setToggled((old) => ({ ...old, [key]: !open }))}
            reload={list.refetch}
            onPlace={named(row) ? (view) => showOnce(view) : undefined}
          />
        )
      })}
    </ListGroup>
  )
  const body = () => {
    if (!list.data && list.isPending) return <StateView loading title="Reading the reviews" />
    if (!list.data) return <LoadErrorState message={messageOf(list.error)} onRetry={() => void list.refetch()} />
    if (rows.length === 0) return <StateView title="No branches to review" message="A branch is listed here when a session works on it, or when it has a pull request." />
    return (
      <TabScroll ref={scroll} bottom={insets.bottom + spacing.xl} refresh={list.refetch}>
        <Problem text={list.isError ? `Not updating: ${messageOf(list.error)}` : null} />
        <Problem text={list.data.stopped ? 'Everything is stopped. No review starts until you resume.' : null} />
        {here.length > 0 ? draw(here) : null}
        {resting.length > 0 ? (
          <View style={styles.resting}>
            <Fold summary={`Without a session · ${resting.length}`} startsOpen={here.length === 0 || resting.some(named)}>
              {draw(resting)}
            </Fold>
          </View>
        ) : null}
      </TabScroll>
    )
  }

  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        leading={<NavBarButton icon={ChevronLeft} accessibilityLabel="Back" onPress={() => (router.canGoBack() ? router.back() : router.replace('/'))} />}
        title="Reviews"
        subtitle={[waiting > 0 && (waiting === 1 ? '1 needs you' : `${waiting} need you`), multipleServers && server.machine].filter(Boolean).join(' · ') || undefined}
      />
      <View style={styles.fill}>{body()}</View>
    </View>
  )
}

type BranchProps = { row: Row; server: PairedServer; open: boolean; stopped: boolean; onToggle: () => void; reload: () => Promise<unknown>; onPlace?: (view: HostInstance | null) => void }

function Branch({ row, server, open, stopped, onToggle, reload, onPlace }: BranchProps) {
  useColorScheme()
  const at = standing(row)
  const subtitle = subtitleOf(row)
  const [deleting, setDeleting] = useState(false)
  const [problem, setProblem] = useState('')
  const many = row.reviews.length > 1
  const remove = async () => {
    setDeleting(false)
    setProblem('')
    try {
      await deleteReviews(server, { machine: row.machine, path: row.path, branch: row.branch })
    } catch (error) {
      if (!routeIfSignedOut(error, server.id)) setProblem(`Could not delete the reviews: ${messageOf(error)}`)
    }
    await reload().catch(() => {})
  }
  return (
    <View ref={onPlace} collapsable={false}>
      <View style={styles.headRow}>
        <Pressable
          onPress={onToggle}
          accessibilityRole="button"
          accessibilityState={{ expanded: open }}
          accessibilityLabel={`${nameOf(row)}, ${at.word}, ${subtitle}`}
          style={({ pressed }) => [styles.head, pressed && styles.pressed]}
        >
          <View style={styles.main}>
            <View style={styles.titleRow}>
              <Text style={styles.title} numberOfLines={1}>
                {nameOf(row)}
              </Text>
              {row.pull ? <Text style={styles.number}>{pullRef(row.pull)}</Text> : null}
            </View>
            <Text style={styles.subtitle} numberOfLines={1}>
              {subtitle}
            </Text>
            <View style={styles.standing}>
              <View style={[styles.dot, { backgroundColor: toneColor(at.tone) }]} />
              <Text style={[styles.standingText, at.tone !== 'muted' && { color: toneColor(at.tone) }]}>{at.word}</Text>
            </View>
          </View>
          <ChevronDown size={18} color={colors.textMuted} strokeWidth={2} style={open ? undefined : styles.closed} />
        </Pressable>
        {row.reviews.length > 0 && !isOpen(row.reviews[0]) ? (
          <View style={styles.trash}>
            <DeleteButton label={`Delete the reviews of ${nameOf(row)}`} onPress={() => setDeleting(true)} />
          </View>
        ) : null}
      </View>
      {problem ? (
        <View style={styles.problem}>
          <NoteLine text={problem} tone="error" />
        </View>
      ) : null}
      <ConfirmModal
        visible={deleting}
        title={`Delete ${many ? `the ${row.reviews.length} reviews` : 'the review'} of ${nameOf(row)}?`}
        message={`${many ? 'Their reports go' : 'Its report goes'} too. The branch and its code stay.`}
        confirmLabel="Delete"
        destructive
        onConfirm={() => void remove()}
        onCancel={() => setDeleting(false)}
      />
      {open ? <BranchBody row={row} server={server} stopped={stopped} help={at.help} reload={reload} /> : null}
    </View>
  )
}

function BranchBody({ row, server, stopped, help, reload }: { row: Row; server: PairedServer; stopped: boolean; help: string; reload: () => Promise<unknown> }) {
  useColorScheme()
  const router = useRouter()
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState('')
  const newest: Review | undefined = row.reviews[0]
  const session = row.sessions[0]
  const offered = newest?.stage === 'offered'
  const canStart = row.there && !stopped
  const act: Act = async (work) => {
    setBusy(true)
    setProblem('')
    try {
      await work()
    } catch (error) {
      if (!routeIfSignedOut(error, server.id)) setProblem(messageOf(error))
    }
    await reload().catch(() => {})
    setBusy(false)
  }
  const ask = () => act(() => askReview(server, session ? { machine: row.machine, name: session.name } : { machine: row.machine, path: row.path }))
  const cancel = () => act(() => cancelReview(server, newest.id))
  const pullUrl = row.pull?.url
  const withoutReview = session ? `Review asks ${session.name} to check the branch and run its tests, once it is idle.` : 'No session works here, so Review starts a read-only one.'

  return (
    <View style={styles.body}>
      {help ? <Text style={styles.help}>{help}</Text> : null}
      {!newest && row.there ? <Text style={styles.help}>{withoutReview}</Text> : null}
      {row.there ? null : <Text style={styles.help}>{`No folder on ${row.machine} is on ${row.branch} now.`}</Text>}
      {newest?.report ? <Report key={newest.id} r={newest} server={server} canFix={canStart} busy={busy} onFix={(findings) => act(() => fixFindings(server, newest.id, findings))} /> : null}
      {newest && !['offered', 'waiting'].includes(newest.stage) ? <Text style={styles.small}>{readBy(newest)}</Text> : null}
      {problem ? <NoteLine text={problem} tone="error" /> : null}
      <Buttons>
        {offered ? <CardButton label="Dismiss" disabled={busy} onPress={() => void cancel()} /> : null}
        {isOpen(newest) ? (
          <CardButton label={newest.stage === 'waiting' ? 'Cancel' : 'Stop waiting'} disabled={busy} onPress={() => void cancel()} />
        ) : (
          <CardButton label={newest && !offered ? 'Review again' : 'Review'} primary={!newest || offered} disabled={busy || !canStart} onPress={() => void ask()} />
        )}
        {session ? (
          <CardButton
            label="Session"
            icon={SquareTerminal}
            onPress={() => router.push(`/session/${encodeURIComponent(server.id)}/${encodeURIComponent(row.machine)}/${encodeURIComponent(session.name)}` as never)}
          />
        ) : null}
        {row.pull && pullUrl ? (
          <CardButton label={pullRef(row.pull)} icon={ExternalLink} onPress={() => void Linking.openURL(pullUrl).catch(() => setProblem(`Could not open ${pullUrl}`))} />
        ) : null}
      </Buttons>
      {row.reviews.length > 1 ? (
        <View>
          <Text style={styles.label}>Earlier reviews</Text>
          {row.reviews.slice(1).map((r) => (
            <Fold key={r.id} summary={`${clock(r.done || r.asked)}  ${r.report ? verdictBox(asEvent(r)).head : `No report: ${r.note}`}`}>
              {r.report ? (
                <View style={styles.earlier}>
                  <Report r={r} server={server} canFix={false} busy={false} />
                </View>
              ) : null}
            </Fold>
          ))}
        </View>
      ) : null}
    </View>
  )
}

function Report({ r, server, canFix, busy, onFix }: { r: Review; server: PairedServer; canFix: boolean; busy: boolean; onFix?: (findings: number[]) => Promise<void> }) {
  useColorScheme()
  const event = asEvent(r)
  const findings = event.findings ?? []
  const [chosen, setChosen] = useState(() => firstPicks(findings))
  const choosing = canFix && !r.sent && findings.length > 0
  const toggle = (index: number) => setChosen((old) => (old.includes(index) ? old.filter((i) => i !== index) : [...old, index]))
  return (
    <>
      <Verdict event={event} />
      <Findings
        event={event}
        serverId={server.id}
        picked={r.sent?.findings ?? chosen}
        decided={Boolean(r.sent)}
        readOnly={!choosing && !r.sent}
        busy={busy}
        onToggle={toggle}
      />
      {r.sent ? <Text style={styles.small}>{`${sentWords(r)}, ${clock(r.sent.at)}`}</Text> : null}
      {choosing && onFix ? (
        <CardButton label={`Fix ${chosen.length} ${chosen.length === 1 ? 'finding' : 'findings'}`} primary busy={busy} disabled={busy || chosen.length === 0} onPress={() => void onFix([...chosen].sort((a, b) => a - b))} />
      ) : null}
    </>
  )
}

const styles = themedStyleSheet(() => ({
  screen: { flex: 1, backgroundColor: colors.bgBase },
  fill: { flex: 1 },
  resting: { marginTop: spacing.md, gap: spacing.sm },
  headRow: { flexDirection: 'row', alignItems: 'center' },
  head: { flex: 1, flexDirection: 'row', alignItems: 'center', gap: spacing.md, paddingHorizontal: spacing.lg, paddingVertical: spacing.md },
  trash: { marginLeft: -spacing.sm, paddingRight: spacing.md },
  problem: { paddingHorizontal: spacing.lg, paddingBottom: spacing.sm },
  pressed: { opacity: feedback.pressedOpacity },
  closed: { transform: [{ rotate: '-90deg' }] },
  main: { flex: 1, minWidth: 0, gap: 2 },
  titleRow: { flexDirection: 'row', alignItems: 'baseline', gap: spacing.sm },
  title: { flexShrink: 1, fontSize: 15, lineHeight: 20, fontWeight: '600', color: colors.textPrimary },
  number: { fontSize: typography.metaSize, color: colors.textMuted, fontVariant: ['tabular-nums'] },
  subtitle: { fontSize: 13, lineHeight: 18, color: colors.textSecondary },
  standing: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  dot: { width: 7, height: 7, borderRadius: 4 },
  standingText: { flexShrink: 1, fontSize: 13, lineHeight: 18, fontWeight: '500', color: colors.textSecondary },
  body: { gap: spacing.sm, paddingHorizontal: spacing.lg, paddingBottom: spacing.lg },
  help: { fontSize: 14, lineHeight: 20, color: colors.textSecondary },
  small: { fontSize: 12, lineHeight: 17, color: colors.textMuted },
  label: { paddingTop: spacing.xs, fontSize: 12, fontWeight: '600', color: colors.textMuted },
  earlier: { gap: spacing.sm, paddingBottom: spacing.sm }
}))
