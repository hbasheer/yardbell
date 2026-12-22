import { PauseAiButton } from '@/mode/PauseAiButton'
import { Bell, Eye, History, Inbox, ListTodo, Plus, Settings, Workflow } from 'lucide-react-native'
import { RefreshControl, ScrollView, Text, View } from 'react-native'
import { ChatRow } from '@/dispatch/ChatRow'
import type { ConversationRow } from '@/dispatch/listModel'
import { inboxRows, inboxRowSubtitle } from '@/inbox/model'
import { nowRows, nowRowSubtitle } from '@/now/model'
import { pipelineFeedRows, pipelineFeedSubtitle } from '@/pipelines/screenModel'
import { reviewFeedRows, reviewFeedSubtitle } from '@/reviews/model'
import { todoFeedRows, todoFeedSubtitle } from '@/todo/model'
import { feedSections, machineRows, type MachineRow, type ServerSession, type ServerState } from '@/state/views'
import { LIST_LEADING_INSET, ListGroup } from '@/ui/ListGroup'
import { ListRow } from '@/ui/ListRow'
import { colors, fixedColors, radii, spacing, themedStyleSheet, useColorScheme } from '@/ui/theme'
import { AgentRow } from './AgentRow'
import { HomeHeader, HeaderIconButton } from './HomeHeader'
import { HomeSectionHeading } from './HomeSectionHeading'
import { MACHINE_SEPARATOR_INSET, MachineRowItem } from './MachineRowItem'

type Props = {
  servers: ServerState[]
  bottomPad: number
  refreshing: boolean
  onRefresh: () => void
  onOpenSettings: () => void
  onOpenActivity: () => void
  onOpenSession: (session: ServerSession) => void
  onOpenMachine: (row: MachineRow) => void
  onMachineMenu: (row: MachineRow) => void
  onOpenNow: (serverId: string) => void
  onOpenInbox: (serverId: string) => void
  onOpenPipelines: (serverId: string) => void
  onOpenReviews: (serverId: string) => void
  onOpenTodo: (serverId: string) => void
  dispatchRows: ConversationRow[]
  dispatchActive: number
  onOpenChat: (row: ConversationRow) => void
  onSeeDispatch: () => void
  onSeeAll: () => void
  onPair: () => void
}

export function FeedTab(props: Props) {
  useColorScheme()
  const sections = feedSections(props.servers)
  const rows = machineRows(props.servers)
  const now = nowRows(props.servers)
  const inbox = inboxRows(props.servers)
  const pipelines = pipelineFeedRows(props.servers)
  const reviews = reviewFeedRows(props.servers)
  const todos = todoFeedRows(props.servers)
  const topCount = now.length + inbox.length + pipelines.length + reviews.length + todos.length
  const isLocal = (row: MachineRow) =>
    props.servers.find((s) => s.server.id === row.serverId)?.state?.machines.find((m) => m.name === row.machine)?.local ?? false

  return (
    <View style={styles.fill}>
      <HomeHeader title="Feed">
        <PauseAiButton servers={props.servers} />
        <HeaderIconButton icon={History} label="Activity" onPress={props.onOpenActivity} />
        <HeaderIconButton icon={Settings} label="Settings" onPress={props.onOpenSettings} />
      </HomeHeader>
      <ScrollView
        style={styles.fill}
        contentContainerStyle={[styles.content, { paddingBottom: props.bottomPad }]}
        refreshControl={
          <RefreshControl
            refreshing={props.refreshing}
            onRefresh={props.onRefresh}
            tintColor={colors.textSecondary}
            colors={[colors.textSecondary]}
            progressBackgroundColor={colors.bgRaised}
          />
        }
      >
        {topCount > 0 ? (
          <View style={styles.inbox}>
            <ListGroup surface="page" separatorInset={LIST_LEADING_INSET}>
              {now.map((row) => (
                <ListRow
                  key={`now:${row.serverId}`}
                  title="Now"
                  subtitle={nowRowSubtitle(row, props.servers.length)}
                  subtitleLines={1}
                  leading={<Bell size={18} color={colors.textSecondary} strokeWidth={2} />}
                  accessory={
                    row.waiting > 0 ? (
                      <View style={styles.count}>
                        <Text style={styles.countText}>{row.waiting > 99 ? '99+' : row.waiting}</Text>
                      </View>
                    ) : undefined
                  }
                  navigates
                  accessibilityLabel={`Now, ${nowRowSubtitle(row, props.servers.length)}`}
                  onPress={() => props.onOpenNow(row.serverId)}
                />
              ))}
              {inbox.map((row) => (
                <ListRow
                  key={row.serverId}
                  title="Inbox"
                  subtitle={inboxRowSubtitle(row, props.servers.length)}
                  subtitleLines={1}
                  leading={<Inbox size={18} color={colors.textSecondary} strokeWidth={2} />}
                  accessory={
                    row.waiting > 0 ? (
                      <View style={styles.count}>
                        <Text style={styles.countText}>{row.waiting > 99 ? '99+' : row.waiting}</Text>
                      </View>
                    ) : undefined
                  }
                  navigates
                  accessibilityLabel={`Inbox, ${inboxRowSubtitle(row, props.servers.length)}`}
                  onPress={() => props.onOpenInbox(row.serverId)}
                />
              ))}
              {pipelines.map((row) => (
                <ListRow
                  key={`pipelines:${row.serverId}`}
                  title="Pipelines"
                  subtitle={pipelineFeedSubtitle(row, props.servers.length)}
                  subtitleLines={1}
                  leading={<Workflow size={18} color={colors.textSecondary} strokeWidth={2} />}
                  accessory={
                    <View style={styles.count}>
                      <Text style={styles.countText}>{row.waiting > 99 ? '99+' : row.waiting}</Text>
                    </View>
                  }
                  navigates
                  accessibilityLabel={`Pipelines, ${pipelineFeedSubtitle(row, props.servers.length)}`}
                  onPress={() => props.onOpenPipelines(row.serverId)}
                />
              ))}
              {reviews.map((row) => (
                <ListRow
                  key={`reviews:${row.serverId}`}
                  title="Reviews"
                  subtitle={reviewFeedSubtitle(row, props.servers.length)}
                  subtitleLines={1}
                  leading={<Eye size={18} color={colors.textSecondary} strokeWidth={2} />}
                  accessory={
                    <View style={styles.count}>
                      <Text style={styles.countText}>{row.waiting > 99 ? '99+' : row.waiting}</Text>
                    </View>
                  }
                  navigates
                  accessibilityLabel={`Reviews, ${reviewFeedSubtitle(row, props.servers.length)}`}
                  onPress={() => props.onOpenReviews(row.serverId)}
                />
              ))}
              {todos.map((row) => (
                <ListRow
                  key={`todo:${row.serverId}`}
                  title="To do"
                  subtitle={todoFeedSubtitle(row, props.servers.length)}
                  subtitleLines={1}
                  leading={<ListTodo size={18} color={colors.textSecondary} strokeWidth={2} />}
                  accessory={
                    row.open > 0 ? (
                      <View style={[styles.count, styles.quiet]}>
                        <Text style={[styles.countText, styles.quietText]}>{row.open > 99 ? '99+' : row.open}</Text>
                      </View>
                    ) : undefined
                  }
                  navigates
                  accessibilityLabel={`To do, ${todoFeedSubtitle(row, props.servers.length)}`}
                  onPress={() => props.onOpenTodo(row.serverId)}
                />
              ))}
            </ListGroup>
          </View>
        ) : null}
        {props.dispatchRows.length > 0 ? (
          <View>
            <HomeSectionHeading
              title="Dispatch"
              count={props.dispatchActive}
              first={topCount === 0}
              link={{ label: 'See all', onPress: props.onSeeDispatch }}
            />
            <ListGroup surface="page" separatorInset={LIST_LEADING_INSET}>
              {props.dispatchRows.map((row) => (
                <ChatRow
                  key={`${row.serverId}:${row.id}`}
                  row={row}
                  machine={props.servers.length > 1 ? row.machine : undefined}
                  onPress={() => props.onOpenChat(row)}
                />
              ))}
            </ListGroup>
          </View>
        ) : null}
        {sections.map((section, index) => (
          <View key={section.kind}>
            <HomeSectionHeading
              title={section.title}
              count={section.total}
              first={index === 0 && topCount === 0 && props.dispatchRows.length === 0}
              link={{ label: 'See all', onPress: props.onSeeAll }}
            />
            <ListGroup surface="page" separatorInset={LIST_LEADING_INSET}>
              {section.shown.map((session) => (
                <AgentRow key={`${session.serverId}:${session.machine}:${session.id}`} session={session} onOpen={props.onOpenSession} />
              ))}
            </ListGroup>
          </View>
        ))}
        <HomeSectionHeading title="Machines" count={rows.length} first={sections.length === 0 && topCount === 0 && props.dispatchRows.length === 0} />
        <ListGroup surface="page" separatorInset={MACHINE_SEPARATOR_INSET}>
          {rows.map((row) => (
            <MachineRowItem key={row.key} row={row} local={isLocal(row)} onOpen={props.onOpenMachine} onMenu={props.onMachineMenu} />
          ))}
          <ListRow
            key="pair"
            title="Pair a server"
            accent
            leading={<Plus size={18} color={colors.accentBlue} strokeWidth={2.2} />}
            onPress={props.onPair}
          />
        </ListGroup>
        {rows.length === 0 ? <Text style={styles.hint}>Waiting for your servers.</Text> : null}
      </ScrollView>
    </View>
  )
}

const styles = themedStyleSheet(() => ({
  fill: { flex: 1 },
  content: { paddingHorizontal: spacing.lg },
  inbox: { marginTop: spacing.xs },
  count: {
    minWidth: 22,
    height: 22,
    paddingHorizontal: 7,
    borderRadius: radii.pill,
    backgroundColor: colors.statusAmber,
    alignItems: 'center',
    justifyContent: 'center'
  },
  countText: { fontSize: 12, fontWeight: '700', color: fixedColors.black, fontVariant: ['tabular-nums'] },
  quiet: { backgroundColor: colors.bgRaised },
  quietText: { color: colors.textSecondary },
  hint: { marginTop: spacing.md, fontSize: 13, color: colors.textMuted, textAlign: 'center' }
}))
