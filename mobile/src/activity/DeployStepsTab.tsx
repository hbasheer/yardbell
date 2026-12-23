import { useQuery } from '@tanstack/react-query'
import { ExternalLink } from 'lucide-react-native'
import { Linking, Pressable, Text, View } from 'react-native'
import { readTab } from '../deploy-steps/api'
import { AddStep, DeploySteps } from '../deploy-steps/DeploySteps'
import { listTitle, pullOf, type DeployList, type Stage } from '../deploy-steps/model'
import { Fold, Pill } from '../dispatch/cards/parts'
import type { Tone } from '../dispatch/cards/model'
import { HomeSectionHeading } from '../home/HomeSectionHeading'
import type { PairedServer } from '../servers/store'
import { ListGroup } from '../ui/ListGroup'
import { LoadErrorState, StateView } from '../ui/StateView'
import { colors, feedback, spacing, themedStyleSheet, useColorScheme } from '../ui/theme'
import { messageOf, Problem, TabScroll } from './parts'

const REFRESH_MS = 60000

const STAGE_TONE: Record<Stage, Tone> = { working: 'muted', waiting: 'muted', due: 'warn', set_aside: 'muted' }

function ListRow({ server, list, reload }: { server: PairedServer; list: DeployList; reload: () => unknown }) {
  useColorScheme()
  const pull = pullOf(list)
  const title = listTitle(list)
  return (
    <View style={styles.list}>
      <View style={styles.head}>
        <Pressable
          onPress={() => void Linking.openURL(pull).catch(() => {})}
          disabled={!pull}
          accessibilityRole={pull ? 'link' : undefined}
          style={({ pressed }) => [styles.title, pressed && styles.pressed]}
        >
          <Text style={styles.titleText}>{title}</Text>
          {pull ? <ExternalLink size={13} color={colors.textMuted} strokeWidth={2} /> : null}
        </Pressable>
        <Pill badge={{ label: list.stage_label, tone: STAGE_TONE[list.stage] ?? 'muted' }} />
      </View>
      <DeploySteps server={server} list={list} reload={reload} />
    </View>
  )
}

function Lists({ server, lists, reload }: { server: PairedServer; lists: DeployList[]; reload: () => unknown }) {
  return (
    <ListGroup surface="page">
      {lists.map((list) => (
        <ListRow key={list.id} server={server} list={list} reload={reload} />
      ))}
    </ListGroup>
  )
}

export function DeployStepsTab({ server, poll, bottom }: { server: PairedServer; poll: boolean; bottom: number }) {
  useColorScheme()
  const read = useQuery({
    queryKey: ['activity', server.id, 'deploy-steps'],
    queryFn: () => readTab(server),
    refetchInterval: poll ? REFRESH_MS : false,
    refetchOnWindowFocus: false,
    retry: 1,
    meta: { serverId: server.id }
  })
  const tab = read.data
  if (!tab && read.isPending) return <StateView loading title="Reading the deploy steps" />
  if (!tab) return <LoadErrorState message={messageOf(read.error)} onRetry={() => void read.refetch()} />
  const reload = () => read.refetch()

  return (
    <TabScroll bottom={bottom} refresh={read.refetch}>
      <Problem text={read.isError ? `Not updating: ${messageOf(read.error)}` : null} />
      <Problem text={tab.trouble} />
      <View style={styles.add}>
        <AddStep server={server} target="ticket" onAdded={reload} />
      </View>
      {tab.tickets.length === 0 ? (
        <StateView
          title="No deploy steps to do"
          message="Steps production needs before or after a deploy, such as a task to run or an ENV key to add, show up here from your agents, their commits and changes, and you."
        />
      ) : null}
      {tab.tickets.map((t, index) => (
        <View key={t.ticket} style={styles.ticket}>
          <HomeSectionHeading title={t.ticket || 'No ticket'} first={index === 0} />
          <Lists server={server} lists={t.lists} reload={reload} />
        </View>
      ))}
      {tab.done.length ? (
        <View style={styles.done}>
          <Fold summary={`Done ${tab.done.length}`}>
            <Lists server={server} lists={tab.done} reload={reload} />
          </Fold>
        </View>
      ) : null}
    </TabScroll>
  )
}

const styles = themedStyleSheet(() => ({
  add: { paddingTop: spacing.sm },
  ticket: { gap: spacing.xs },
  list: { gap: spacing.md, paddingHorizontal: spacing.lg, paddingVertical: spacing.md },
  head: { flexDirection: 'row', alignItems: 'flex-start', justifyContent: 'space-between', gap: spacing.sm },
  title: { flex: 1, minWidth: 0, flexDirection: 'row', alignItems: 'center', flexWrap: 'wrap', gap: spacing.xs },
  titleText: { fontSize: 14, fontWeight: '600', lineHeight: 20, color: colors.textPrimary },
  done: { marginTop: spacing.lg },
  pressed: { opacity: feedback.pressedOpacity }
}))
