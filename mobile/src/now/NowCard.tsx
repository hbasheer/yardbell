import type { ComponentType } from 'react'
import { Linking, Pressable, Text } from 'react-native'
import { CircleCheck, CircleQuestionMark, CircleSlash, CircleX, Flag, GitMerge, GitPullRequest, Hourglass, ListChecks, OctagonAlert, Rocket, SquareTerminal, Workflow } from 'lucide-react-native'
import { AddStep, DeploySteps } from '../deploy-steps/DeploySteps'
import { pullOf, stepsLine, type DeployList } from '../deploy-steps/model'
import { optionLabel, pullNoun, pullRef, readable, type Badge, type Tone } from '../dispatch/cards/model'
import { Buttons, CardButton, CardFrame, CardHead, NoteLine, ScreenBox } from '../dispatch/cards/parts'
import type { ActionEvent, Decision } from '../dispatch/types'
import { FollowUpCard } from '../followups/FollowUps'
import { ago, tokenCount, waitKey, type Run } from '../pipelines/model'
import { HeldBox, NeedBox, PauseBox, type NeedAction } from '../pipelines/NeedBox'
import { pauseBox, pullWords } from '../pipelines/screenModel'
import type { PairedServer } from '../servers/store'
import type { PullView } from '../state/types'
import { StepCard } from '../steps/StepCard'
import type { AgentChoice } from '../steps/StepEditor'
import { colors, feedback, themedStyleSheet, typography, useColorScheme } from '../ui/theme'
import type { Card, Ended, Kind, NowList } from './model'

type IconProps = { size?: number; color?: string; strokeWidth?: number }

const LOOK: Record<Kind, [ComponentType<IconProps>, Tone]> = {
  question: [CircleQuestionMark, 'warn'],
  run: [Workflow, 'warn'],
  step: [Workflow, 'warn'],
  approval: [Workflow, 'warn'],
  deploy: [Rocket, 'warn'],
  stopped: [OctagonAlert, 'error'],
  stuck: [Hourglass, 'warn'],
  pull: [GitPullRequest, 'error'],
  review: [ListChecks, 'warn'],
  merge: [GitMerge, 'warn'],
  ready: [GitMerge, 'ok'],
  proposal: [Workflow, 'warn'],
  followup: [Flag, 'warn'],
  ended: [CircleCheck, 'ok']
}

const ENDED: Record<Ended['outcome'], [ComponentType<IconProps>, Tone]> = {
  done: [CircleCheck, 'ok'],
  failed: [CircleX, 'error'],
  dropped: [CircleSlash, 'muted']
}

export type Acts = {
  server: PairedServer
  busy: (card: Card) => string | null
  problem: (card: Card) => string | null
  answer: (card: Card, key: string) => void
  hide: (card: Card) => void
  send: (card: Card) => void
  merge: (card: Card) => void
  review: (card: Card) => void
  openRun: (run: Run) => void
  openEnded: (ended: Ended) => void
  openSession: (machine: string, name: string) => void
  decideStep: (card: Card, step: ActionEvent) => (decision: Decision, input?: Record<string, unknown>, again?: boolean) => Promise<void>
  actOnRun: (card: Card, run: Run) => (action: NeedAction, value?: string | number) => Promise<boolean>
  dropRun: (card: Card, run: Run) => void
  reload: () => Promise<unknown>
  dropped: (ids: string[]) => void
  droppedStep: (id: string) => void
  machines?: string[]
  agents?: AgentChoice[]
}

const openUrl = (url: string) => void Linking.openURL(url).catch(() => {})

function riskBadge(pull?: PullView): Badge | undefined {
  if (!pull) return undefined
  const { risk, riskTone } = pullWords(pull)
  return risk ? { label: risk, tone: riskTone === 'bad' ? 'error' : riskTone || 'muted' } : undefined
}

function SessionCard({ card, a }: { card: Card; a: Acts }) {
  useColorScheme()
  const [Icon, tone] = LOOK[card.kind]
  const doing = a.busy(card)
  const problem = a.problem(card)
  const { pull, kind } = card
  const main: [string, () => void] | null =
    kind === 'review'
      ? ['Open the review', () => a.review(card)]
      : (kind === 'ready' || kind === 'merge') && card.name && pull
        ? ['Merge', () => a.merge(card)]
        : kind === 'pull' && card.event !== undefined
          ? ['Send to the agent', () => a.send(card)]
          : null
  const opens = Boolean(card.name) && kind !== 'review'
  const where = [card.name ? `${card.name} on ${card.machine}` : card.machine, ago(card.since)].filter(Boolean).join(' · ')
  const terminal = kind === 'question' || kind === 'stopped'
  return (
    <CardFrame>
      <CardHead icon={Icon} tint={tone} title={card.title} where={where} whereLines={2} badge={kind === 'review' ? undefined : riskBadge(pull)} />
      {pull && kind !== 'review' ? (
        <Pressable onPress={() => openUrl(pull.url)} accessibilityRole="link" hitSlop={6} style={({ pressed }) => [styles.link, pressed && styles.pressed]}>
          <Text style={styles.linkText} numberOfLines={1}>{`View ${pullNoun(pull).toLowerCase()} ${pullRef(pull)}`}</Text>
        </Pressable>
      ) : null}
      {card.text ? terminal ? <ScreenBox text={readable(card.text)} /> : <Text style={styles.text}>{card.text}</Text> : null}
      {problem ? <NoteLine text={problem} tone="error" /> : null}
      <Buttons>
        {card.choices.map((choice, at) => (
          <CardButton
            key={choice.key}
            label={optionLabel(choice.label)}
            whole
            primary={at === 0}
            busy={doing === `answer:${choice.key}`}
            disabled={doing !== null}
            onPress={() => a.answer(card, choice.key)}
          />
        ))}
        {card.can_hide ? <CardButton label="Not now" busy={doing === 'hide'} disabled={doing !== null} onPress={() => a.hide(card)} /> : null}
        {opens ? (
          <CardButton label="Open session" icon={SquareTerminal} primary={!main && !card.choices.length} onPress={() => a.openSession(card.machine, card.name)} />
        ) : null}
        {main ? <CardButton label={main[0]} primary busy={doing === 'main'} disabled={doing !== null} onPress={main[1]} /> : null}
      </Buttons>
    </CardFrame>
  )
}

function RunsCard({ card, run, a }: { card: Card; run: Run; a: Acts }) {
  useColorScheme()
  const d = run.definition
  const doing = a.busy(card)
  const problem = a.problem(card)
  const act = a.actOnRun(card, run)
  const paused = d && run.state === 'waiting' ? pauseBox(run, d) : null
  const live = run.terminals?.find((t) => t.current)
  return (
    <CardFrame>
      <Pressable onPress={() => a.openRun(run)} accessibilityRole="link" accessibilityLabel={`Open the run ${card.title}`} style={({ pressed }) => pressed && styles.pressed}>
        <CardHead icon={Workflow} tint="warn" title={card.title} where={[run.pipeline_name || run.pipeline, ago(card.since)].filter(Boolean).join(' · ')} whereLines={2} />
      </Pressable>
      {paused ? (
        <PauseBox box={paused} busy={doing} act={act} onDrop={() => a.dropRun(card, run)} onOpen={openUrl} />
      ) : d && run.state === 'waiting' ? (
        <NeedBox key={waitKey(run)} run={run} d={d} busy={doing} act={act} onDrop={() => a.dropRun(card, run)} />
      ) : run.held ? (
        <HeldBox run={run} busy={doing} act={act} />
      ) : card.text ? (
        <Text style={styles.text}>{card.text}</Text>
      ) : null}
      {problem ? <NoteLine text={problem} tone="error" /> : null}
      {live ? (
        <Buttons>
          <CardButton label="Open session" icon={SquareTerminal} onPress={() => a.openSession(live.machine, live.name)} />
        </Buttons>
      ) : null}
    </CardFrame>
  )
}

function EndedCard({ card, ended, a }: { card: Card; ended: Ended; a: Acts }) {
  useColorScheme()
  const [Icon, tone] = ENDED[ended.outcome] || LOOK.ended
  const doing = a.busy(card)
  const problem = a.problem(card)
  const where = [ended.tokens > 0 ? `${tokenCount(ended.tokens)} tokens` : '', ago(card.since)].filter(Boolean).join(' · ')
  return (
    <CardFrame>
      <Pressable onPress={() => a.openEnded(ended)} accessibilityRole="link" accessibilityLabel={`Open the run ${card.title}`} style={({ pressed }) => pressed && styles.pressed}>
        <CardHead icon={Icon} tint={tone} title={card.title} where={where} whereLines={2} badge={riskBadge(card.pull)} />
      </Pressable>
      {card.text ? <Text style={styles.text}>{card.text}</Text> : null}
      {problem ? <NoteLine text={problem} tone="error" /> : null}
      <Buttons>
        <CardButton label="Got it" busy={doing === 'hide'} disabled={doing !== null} onPress={() => a.hide(card)} />
        {ended.pull_url ? <CardButton label="Open pull request" onPress={() => openUrl(ended.pull_url!)} /> : null}
        <CardButton label="Open run" primary onPress={() => a.openEnded(ended)} />
      </Buttons>
    </CardFrame>
  )
}

// A tick or a drop leaves the card for the next read to settle, since the list may still be due.
function DeployCard({ card, list, a }: { card: Card; list: DeployList; a: Acts }) {
  useColorScheme()
  const doing = a.busy(card)
  const problem = a.problem(card)
  const pull = pullOf(list)
  const where = [stepsLine({ ...list, list: list.id }), ago(card.since)].filter(Boolean).join(' · ')
  return (
    <CardFrame>
      <Pressable
        onPress={() => openUrl(pull)}
        disabled={!pull}
        accessibilityRole={pull ? 'link' : undefined}
        accessibilityLabel={pull ? `Open ${card.title}` : undefined}
        style={({ pressed }) => pressed && styles.pressed}
      >
        <CardHead icon={Rocket} tint="warn" title={card.title} where={where} whereLines={2} />
      </Pressable>
      <DeploySteps server={a.server} list={list} reload={a.reload} limit={5} onDropped={a.droppedStep} />
      <AddStep server={a.server} target={{ list: list.id }} onAdded={a.reload} />
      {problem ? <NoteLine text={problem} tone="error" /> : null}
      {card.can_hide ? (
        <Buttons>
          <CardButton label="Not now" busy={doing === 'hide'} disabled={doing !== null} onPress={() => a.hide(card)} />
        </Buttons>
      ) : null}
    </CardFrame>
  )
}

// Until the list brings what a card draws, its title says what it is about.
function TitleOnly({ card }: { card: Card }) {
  const [Icon, tone] = LOOK[card.kind]
  return (
    <CardFrame>
      <CardHead icon={Icon} tint={tone} title={card.title} where={ago(card.since)} />
    </CardFrame>
  )
}

export function NowCard({ card, list, a }: { card: Card; list: NowList; a: Acts }) {
  if (card.kind === 'step' || card.kind === 'proposal') {
    const step = card.kind === 'step' ? list.steps[`${card.conversation}:${card.about}`] : list.proposals[card.about]
    if (!step) return <TitleOnly card={card} />
    return <StepCard step={step} onDecide={a.decideStep(card, step)} onOpenSession={a.openSession} machines={a.machines} agents={a.agents} />
  }
  if (card.kind === 'run' || card.kind === 'approval') {
    const run = list.runs[card.about]
    return run ? <RunsCard card={card} run={run} a={a} /> : <TitleOnly card={card} />
  }
  if (card.kind === 'followup') {
    const group = list.followups[card.id]
    return group ? <FollowUpCard server={a.server} group={group} reload={a.reload} onDropped={a.dropped} /> : <TitleOnly card={card} />
  }
  if (card.kind === 'deploy') {
    const steps = list.deploy_steps?.[card.id]
    return steps ? <DeployCard card={card} list={steps} a={a} /> : <TitleOnly card={card} />
  }
  if (card.ended) return <EndedCard card={card} ended={card.ended} a={a} />
  return <SessionCard card={card} a={a} />
}

const styles = themedStyleSheet(() => ({
  link: { alignSelf: 'flex-start' },
  linkText: { fontSize: 13, fontWeight: '600', color: colors.accentBlue },
  text: { fontSize: typography.bodySize, lineHeight: 20, color: colors.textPrimary },
  pressed: { opacity: feedback.pressedOpacity }
}))
