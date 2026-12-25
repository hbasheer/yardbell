import { AiPauseBanner } from '@/mode/AiPauseBanner'
import { useFocusEffect, useRouter } from 'expo-router'
import { Check, ChevronLeft } from 'lucide-react-native'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Pressable, RefreshControl, ScrollView, Text, View } from 'react-native'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { routeIfSignedOut } from '@/api/signedOut'
import { NoticeBanner } from '@/changes/NoticeBanner'
import type { Notice } from '@/changes/useChangesActions'
import { restoreStep, undoDrop } from '@/deploy-steps/api'
import { decideStep, sendToSession } from '@/dispatch/api'
import { pullRef } from '@/dispatch/cards/model'
import { dispatchHref } from '@/dispatch/listModel'
import { undoFollowUps } from '@/followups/api'
import { sessionHref } from '@/home/presentation'
import { decideProposal } from '@/inbox/api'
import { takeOver } from '@/mode/api'
import { actOnRun, dropRun } from '@/pipelines/api'
import { ago, type Run } from '@/pipelines/model'
import { dropConfirm, runHref } from '@/pipelines/screenModel'
import { reviewsHref } from '@/reviews/model'
import type { PairedServer } from '@/servers/store'
import { useServerState } from '@/state/useServerState'
import { StopBanner } from '@/stop/StopBanner'
import { ConfirmModal } from '@/ui/ConfirmModal'
import { PageField } from '@/ui/PageField'
import { NavBar, NavBarSubtitleText } from '@/ui/NavBar'
import { NavBarButton } from '@/ui/NavBarButton'
import { LoadErrorState, StateView } from '@/ui/StateView'
import { colors, feedback, radii, spacing, themedStyleSheet, typography, useColorScheme } from '@/ui/theme'
import { useAppActive } from '@/ui/useAppActive'
import { useKeyboardHeight } from '@/ui/useKeyboardHeight'
import { answerAsk, answerQuestion, dismissAsk, hideCard, listNow, mergePull, sendBack, showCard, skipNext, startNext } from './api'
import { mergeConfirm, riskOf, sayWhere, sectionsOf, settled, sureConfirm, visible, type Acted, type Card, type NextItem, type NowList, type Risky, type Summary } from './model'
import { NextList } from './NextList'
import { NowCard, type Acts } from './NowCard'

const REFRESH_MS = 5000
const UNDO_MS = 8000

class AskAgain extends Error {}

type Dropped = { followups: string[] } | { step: string; deleted?: boolean }

type Asking = { kind: 'merge'; card: Card } | { kind: 'sure'; card: Card; risk: Risky } | { kind: 'drop'; card: Card; run: Run }

const messageOf = (error: unknown) => (error instanceof Error ? error.message : String(error))

const without = <T,>(record: Record<string, T>, key: string) => Object.fromEntries(Object.entries(record).filter(([k]) => k !== key))

function Hidden({ cards, onShow }: { cards: Card[]; onShow: (card: Card) => void }) {
  useColorScheme()
  const [open, setOpen] = useState(false)
  return (
    <View style={styles.hidden} accessibilityLabel="Hidden">
      <View style={styles.hiddenHead}>
        <Text style={styles.muted}>{`${cards.length} hidden`}</Text>
        <Pressable onPress={() => setOpen(!open)} accessibilityRole="button" accessibilityState={{ expanded: open }} hitSlop={8}>
          <Text style={styles.link}>{open ? 'Show less' : 'Show'}</Text>
        </Pressable>
      </View>
      {open
        ? cards.map((card) => (
            <View key={card.id} style={styles.hiddenRow}>
              <View style={styles.hiddenWords}>
                <Text style={styles.hiddenTitle}>{card.title}</Text>
                <Text style={styles.muted}>{[card.name ? `${card.name} on ${card.machine}` : card.machine, ago(card.since)].filter(Boolean).join(' · ')}</Text>
              </View>
              <Pressable
                onPress={() => onShow(card)}
                accessibilityRole="button"
                accessibilityLabel={`Show ${card.title} again`}
                hitSlop={6}
                style={({ pressed }) => [styles.again, pressed && styles.pressed]}
              >
                <Text style={styles.againText}>Show again</Text>
              </Pressable>
            </View>
          ))
        : null}
    </View>
  )
}

type SendBackProps = { visible: boolean; line: string; onLine: (line: string) => void; onSend: (line: string) => void; onClose: () => void }

function SendBackSheet({ visible, line, onLine, onSend, onClose }: SendBackProps) {
  return (
    <ConfirmModal
      visible={visible}
      title="Send it back to the AI?"
      message="What should it change? The AI goes on with your line."
      details={<PageField value={line} onChangeText={onLine} maxLength={500} accessibilityLabel="What the AI should change" multiline />}
      confirmLabel="Send back"
      confirmDisabled={!line.trim()}
      onConfirm={() => onSend(line.trim())}
      onCancel={onClose}
    />
  )
}

function Dropped({ deleted, onUndo }: { deleted: boolean; onUndo: () => void }) {
  useColorScheme()
  return (
    <View style={styles.dropped} accessibilityRole="alert">
      <Text style={styles.droppedText}>{deleted ? 'Deleted' : 'Dropped'}</Text>
      <Pressable onPress={onUndo} accessibilityRole="button" accessibilityLabel={deleted ? 'Undo the delete' : 'Undo the drop'} hitSlop={10}>
        <Text style={styles.link}>Undo</Text>
      </Pressable>
    </View>
  )
}

export function NowScreen({ server, serverCount }: { server: PairedServer; serverCount: number }) {
  useColorScheme()
  const router = useRouter()
  const insets = useSafeAreaInsets()
  const { state } = useServerState(server)
  const foreground = useAppActive()
  const typing = useKeyboardHeight().height > 0
  const [list, setList] = useState<NowList | null>(null)
  const [acted, setActed] = useState<Acted[]>([])
  const [busy, setBusy] = useState<Record<string, string>>({})
  const [problems, setProblems] = useState<Record<string, string>>({})
  const [loadError, setLoadError] = useState<string | null>(null)
  const [notice, setNotice] = useState<Notice | null>(null)
  const [asking, setAsking] = useState<Asking | null>(null)
  const [sending, setSending] = useState<{ card: Card; summary: Summary } | null>(null)
  const [sendOpen, setSendOpen] = useState(false)
  const [drafts, setDrafts] = useState<Record<string, string>>({})
  const [dropped, setDropped] = useState<Dropped | null>(null)
  const [refreshing, setRefreshing] = useState(false)
  const [giving, setGiving] = useState<string | null>(null)
  const latest = useRef(0)
  const held = useRef<NowList | null>(null)
  const typingNow = useRef(typing)

  // A card someone types in keeps its place, so a list that comes meanwhile waits for the keyboard to close.
  useEffect(() => {
    typingNow.current = typing
    if (typing || !held.current) return
    setList(held.current)
    held.current = null
  }, [typing])

  const load = useCallback(async (): Promise<NowList | null> => {
    const asked = ++latest.current
    try {
      const found = await listNow(server)
      if (asked !== latest.current) return found
      setLoadError(null)
      setActed((before) => settled(found.cards, before, Date.now()))
      if (typingNow.current) held.current = found
      else setList(found)
      return found
    } catch (error) {
      if (asked !== latest.current || routeIfSignedOut(error, server.id)) return null
      setLoadError(messageOf(error))
      return null
    }
  }, [server])

  useFocusEffect(
    useCallback(() => {
      if (!foreground) return
      void load()
      const timer = setInterval(() => void load(), REFRESH_MS)
      return () => clearInterval(timer)
    }, [load, foreground])
  )

  const waiting = state?.now
  useEffect(() => {
    if (waiting !== undefined) void load()
  }, [waiting, load])

  useEffect(() => {
    if (!dropped) return
    const timer = setTimeout(() => setDropped(null), UNDO_MS)
    return () => clearTimeout(timer)
  }, [dropped])

  const machines = useMemo(() => state?.machines.map((machine) => machine.name), [state])
  const agents = useMemo(() => state?.agents?.map(({ name, label }) => ({ name, label })), [state])

  const leave = (card: Card) => setActed((before) => [...before, { id: card.id, state: card.state, at: Date.now() }])

  const tell = (card: Card, text: string, found: NowList | null) => {
    if (sayWhere(found?.cards ?? null, card) === 'card') setProblems((before) => ({ ...before, [card.id]: text }))
    else setNotice({ kind: 'error', text })
  }

  // stays: after Send back or Take over the pull request is still ready to merge, so the card is not put away.
  const decide = async (card: Card, what: string, work: () => Promise<unknown>, stays = false): Promise<boolean> => {
    setBusy((before) => ({ ...before, [card.id]: what }))
    setProblems((before) => without(before, card.id))
    let worked = false
    let failed: string | null = null
    try {
      await work()
      worked = true
      if (!stays) leave(card)
    } catch (error) {
      if (!(error instanceof AskAgain) && !routeIfSignedOut(error, server.id)) failed = messageOf(error)
    }
    setBusy((before) => without(before, card.id))
    const found = await load()
    if (failed !== null) tell(card, failed, found)
    return worked
  }

  const openSession = (machine: string, name: string) => {
    const href = sessionHref({ serverId: server.id, machine, tmux: name })
    if (href) router.push(href as never)
  }

  const acts: Acts = {
    server,
    busy: (card) => busy[card.id] ?? null,
    problem: (card) => problems[card.id] ?? null,
    answer: (card, key) => void decide(card, `answer:${key}`, () => answerQuestion(server, card, key)),
    answerAsk: (card, answer) => decide(card, 'key' in answer ? `answer:${answer.key}` : 'send', () => answerAsk(server, card.conversation, card.about, answer)),
    dismissAsk: (card) => void decide(card, 'dismiss', () => dismissAsk(server, card.conversation, card.about)),
    openConversation: (conversation) => router.push(dispatchHref(server.id, conversation) as never),
    sendBack: (card, summary) => {
      setSending({ card, summary })
      setSendOpen(true)
    },
    takeOver: (card) =>
      void decide(
        card,
        'take-over',
        async () => {
          await takeOver(server, card.machine, card.name)
          setNotice({ kind: 'info', text: `${card.name} is yours now.` })
        },
        true
      ),
    hide: (card) => void decide(card, 'hide', () => hideCard(server, card)),
    send: (card) =>
      void decide(card, 'main', async () => {
        const sent = await sendToSession(server, card.conversation, card.event ?? 0)
        setNotice({ kind: 'info', text: sent.step?.status === 'pending' ? 'It waits for you under To approve.' : `Sent to ${card.name}.` })
      }),
    merge: (card) => setAsking({ kind: 'merge', card }),
    review: (card) => {
      hideCard(server, card).catch(() => {})
      router.push((card.conversation ? dispatchHref(server.id, card.conversation) : reviewsHref(server.id)) as never)
    },
    openRun: (run) => router.push(runHref(server.id, run.id, run.pipeline) as never),
    openEnded: (ended) => router.push(runHref(server.id, ended.run, ended.pipeline) as never),
    openSession,
    decideStep: (card, step) => async (decision, input, again) => {
      try {
        if (card.kind === 'step') await decideStep(server, card.conversation, step.id, { decision, input, again })
        else await decideProposal(server, step.id, decision, input)
      } catch (error) {
        if (routeIfSignedOut(error, server.id)) return
        const found = await load()
        if (sayWhere(found?.cards ?? null, card) === 'notice') setNotice({ kind: 'error', text: messageOf(error) })
        throw error
      }
      leave(card)
      await load()
    },
    actOnRun: (card, run) => (action, value) => decide(card, action, () => actOnRun(server, run.id, action, value, run.card?.pull?.head)),
    dropRun: (card, run) => setAsking({ kind: 'drop', card, run }),
    reload: load,
    dropped: (ids) => setDropped({ followups: ids }),
    droppedStep: (id) => setDropped({ step: id }),
    deletedStep: (id) => setDropped({ step: id, deleted: true }),
    machines,
    agents
  }

  // A merge the server wants to be sure of comes back with its risk, and is asked once more.
  const merge = async (card: Card, sure: boolean) => {
    let risk: Risky | null = null
    await decide(card, 'main', async () => {
      try {
        await mergePull(server, card, sure)
      } catch (error) {
        risk = sure ? null : riskOf(error)
        throw risk ? new AskAgain() : error
      }
      setNotice({ kind: 'info', text: `Merged ${pullRef(card.pull)}.` })
    })
    if (risk) setAsking({ kind: 'sure', card, risk })
  }

  const confirm = () => {
    const ask = asking
    if (!ask) return
    if (ask.kind === 'drop') {
      void decide(ask.card, 'drop', () => dropRun(server, ask.run.id))
      return
    }
    void merge(ask.card, ask.kind === 'sure')
  }

  const showAgain = async (card: Card) => {
    try {
      await showCard(server, card)
      setActed((before) => before.filter((a) => a.id !== card.id))
    } catch (error) {
      if (!routeIfSignedOut(error, server.id)) setNotice({ kind: 'error', text: messageOf(error) })
    }
    await load()
  }

  const undo = async () => {
    const was = dropped
    setDropped(null)
    if (!was) return
    try {
      if ('step' in was) await (was.deleted ? restoreStep : undoDrop)(server, was.step)
      else await undoFollowUps(server, was.followups)
    } catch (error) {
      if (!routeIfSignedOut(error, server.id)) setNotice({ kind: 'error', text: messageOf(error) })
    }
    await load()
  }

  const give = async (item: NextItem, skip: boolean) => {
    setGiving(item.key)
    try {
      if (skip) {
        await skipNext(server, item.key)
        setNotice({ kind: 'info', text: `The AI leaves ${item.id}.` })
      } else {
        const given = await startNext(server, [item.key])
        const left = given.left?.[0]
        const taken = item.place ? `The AI takes ${item.id} now.` : `${item.id} has no project yet, so the AI first proposes one.`
        setNotice(left ? { kind: 'error', text: left.why } : { kind: 'info', text: taken })
      }
    } catch (error) {
      if (!routeIfSignedOut(error, server.id)) setNotice({ kind: 'error', text: messageOf(error) })
    }
    setGiving(null)
    await load()
  }

  const pull = async () => {
    setRefreshing(true)
    await load()
    setRefreshing(false)
  }

  const cards = list ? visible(list.cards, acted, Date.now()) : []
  const asked =
    asking?.kind === 'merge' && asking.card.pull
      ? { ...mergeConfirm(asking.card.pull), confirmLabel: 'Merge', destructive: false }
      : asking?.kind === 'sure'
        ? { ...sureConfirm(asking.risk), confirmLabel: 'Merge it', destructive: true }
        : asking?.kind === 'drop'
        ? (({ title, body, confirm: label }) => ({ title, message: body, confirmLabel: label, destructive: true }))(dropConfirm(asking.run))
        : null

  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        title="Now"
        subtitle={serverCount > 1 ? <NavBarSubtitleText>{server.machine}</NavBarSubtitleText> : undefined}
        leading={
          <NavBarButton
            icon={ChevronLeft}
            accessibilityLabel="Back"
            onPress={() => (router.canGoBack() ? router.back() : router.replace('/'))}
          />
        }
      />
      <StopBanner server={server} stop={state?.stop} />
      <AiPauseBanner server={server} ai={state?.ai} />
      {list === null ? (
        loadError ? (
          <LoadErrorState message={loadError} onRetry={() => void load()} bottomInset={insets.bottom} />
        ) : (
          <StateView loading title="Loading what waits for you" bottomInset={insets.bottom} />
        )
      ) : (
        <ScrollView
          style={styles.fill}
          contentContainerStyle={[styles.content, { paddingBottom: insets.bottom + spacing.xl }, cards.length === 0 && styles.grow]}
          keyboardShouldPersistTaps="handled"
          keyboardDismissMode="on-drag"
          refreshControl={
            <RefreshControl
              refreshing={refreshing}
              onRefresh={() => void pull()}
              tintColor={colors.textSecondary}
              colors={[colors.textSecondary]}
              progressBackgroundColor={colors.bgRaised}
            />
          }
        >
          {loadError ? <Text style={styles.error}>{`Could not refresh: ${loadError}`}</Text> : null}
          {notice ? (
            <View style={styles.bleed}>
              <NoticeBanner notice={notice} onDismiss={() => setNotice(null)} />
            </View>
          ) : null}
          {dropped ? <Dropped deleted={'step' in dropped && dropped.deleted === true} onUndo={() => void undo()} /> : null}
          {sectionsOf(cards).map((section) => (
            <View key={section.title}>
              <Text style={styles.heading} accessibilityRole="header">
                {section.title}
                <Text style={styles.headingCount}>{`  ${section.cards.length}`}</Text>
              </Text>
              {section.cards.map((card) => (
                <View key={card.id} style={styles.item}>
                  <NowCard card={card} list={list} a={acts} />
                </View>
              ))}
            </View>
          ))}
          {cards.length === 0 ? (
            <View style={styles.fill}>
              <StateView icon={Check} title="Nothing waits for you" message="Questions from your agents, steps to approve and pull requests that need you show up here." />
            </View>
          ) : null}
          <NextList items={list.next ?? []} problem={list.next_problem} busy={giving} onStart={(item) => void give(item, false)} onSkip={(item) => void give(item, true)} />
          {list.hidden.length ? <Hidden cards={list.hidden} onShow={(card) => void showAgain(card)} /> : null}
        </ScrollView>
      )}
      <ConfirmModal
        visible={asked !== null}
        title={asked?.title ?? ''}
        message={asked?.message}
        confirmLabel={asked?.confirmLabel}
        destructive={asked?.destructive}
        onConfirm={confirm}
        onCancel={() => setAsking(null)}
      />
      <SendBackSheet
        visible={sendOpen}
        line={sending ? (drafts[sending.card.id] ?? '') : ''}
        onLine={(line) => {
          if (sending) setDrafts((before) => ({ ...before, [sending.card.id]: line }))
        }}
        onClose={() => setSendOpen(false)}
        onSend={(line) => {
          const sent = sending
          setSendOpen(false)
          if (!sent) return
          void decide(
            sent.card,
            'send-back',
            async () => {
              await sendBack(server, sent.summary.conversation, line)
              setDrafts((before) => without(before, sent.card.id))
              setNotice({ kind: 'info', text: 'Sent back to the AI.' })
            },
            true
          )
        }}
      />
    </View>
  )
}

const styles = themedStyleSheet(() => ({
  screen: { flex: 1, backgroundColor: colors.bgBase },
  fill: { flex: 1 },
  grow: { flexGrow: 1 },
  content: { paddingHorizontal: spacing.lg, paddingTop: spacing.xs },
  bleed: { marginHorizontal: -spacing.lg },
  heading: { paddingHorizontal: spacing.xs, marginTop: 18, marginBottom: 8, fontSize: 15, fontWeight: '600', color: colors.textPrimary },
  headingCount: { fontWeight: '500', color: colors.textMuted, fontVariant: ['tabular-nums'] },
  item: { marginBottom: spacing.md },
  error: { marginTop: spacing.sm, fontSize: 13, color: colors.statusRed },
  link: { fontSize: 14, fontWeight: '600', color: colors.accentBlue },
  muted: { fontSize: typography.metaSize, lineHeight: 17, color: colors.textMuted },
  pressed: { opacity: feedback.pressedOpacity },
  dropped: {
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    marginTop: spacing.sm,
    paddingHorizontal: spacing.md,
    minHeight: 44,
    borderRadius: radii.control,
    backgroundColor: colors.bgRaised
  },
  droppedText: { fontSize: 14, color: colors.textSecondary },
  hidden: { marginTop: spacing.lg, paddingTop: spacing.md, gap: spacing.sm, borderTopWidth: 1, borderTopColor: colors.borderSubtle },
  hiddenHead: { flexDirection: 'row', alignItems: 'center', gap: spacing.md, paddingHorizontal: spacing.xs },
  hiddenRow: {
    flexDirection: 'row',
    alignItems: 'center',
    gap: spacing.md,
    padding: spacing.md,
    borderRadius: radii.control,
    backgroundColor: colors.bgRaised
  },
  hiddenWords: { flex: 1, minWidth: 0, gap: 2 },
  hiddenTitle: { fontSize: 14, fontWeight: '600', color: colors.textPrimary },
  again: { minHeight: 44, justifyContent: 'center', paddingHorizontal: spacing.sm },
  againText: { fontSize: 14, fontWeight: '600', color: colors.accentBlue }
}))
