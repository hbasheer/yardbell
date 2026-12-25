import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { ExternalLink } from 'lucide-react-native'
import { Linking, Pressable, Text, View } from 'react-native'
import { readTab } from '../deploy-steps/api'
import { AddStep, DeletedBar, DeletedSteps, DeploySteps, useUndoDelete } from '../deploy-steps/DeploySteps'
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

type Shared = { server: PairedServer; reload: () => unknown; onDeleted: (id: string) => void }

function ListRow({ server, list, reload, onDeleted }: Shared & { list: DeployList }) {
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
      <DeploySteps server={server} list={list} reload={reload} onDeleted={onDeleted} />
    </View>
  )
}

function Lists({ lists, ...shared }: Shared & { lists: DeployList[] }) {
  return (
    <ListGroup surface="page">
      {lists.map((list) => (
        <ListRow key={list.id} {...shared} list={list} />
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
  const [failed, setFailed] = useState<string | null>(null)
  const reload = () => read.refetch()
  const { deleted, setDeleted, undo } = useUndoDelete(server, reload, setFailed)
  const tab = read.data
  if (!tab && read.isPending) return <StateView loading title="Reading the deploy steps" />
  if (!tab) return <LoadErrorState message={messageOf(read.error)} onRetry={() => void read.refetch()} />
  const onDeleted = (id: string) => {
    setFailed(null)
    setDeleted(id)
  }
  const shared = { server, reload, onDeleted }

  return (
    <TabScroll bottom={bottom} refresh={read.refetch}>
      <Problem text={read.isError ? `Not updating: ${messageOf(read.error)}` : null} />
      <Problem text={tab.trouble} />
      {deleted ? (
        <View style={styles.add}>
          <DeletedBar onUndo={() => void undo()} />
        </View>
      ) : null}
      <Problem text={failed} />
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
          <Lists {...shared} lists={t.lists} />
        </View>
      ))}
      {tab.done.length ? (
        <View style={styles.done}>
          <Fold summary={`Done ${tab.done.length}`}>
            <Lists {...shared} lists={tab.done} />
          </Fold>
        </View>
      ) : null}
      {tab.deleted?.length ? (
        <View style={styles.done}>
          <DeletedSteps server={server} steps={tab.deleted} onRestored={reload} fail={setFailed} />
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
