import { useQuery } from '@tanstack/react-query'
import { useIsFocused, useRouter } from 'expo-router'
import { ArrowUp, Check, ChevronLeft, FolderGit2, FolderInput, ListTodo, RotateCcw, SquareTerminal, Undo2 } from 'lucide-react-native'
import { useState } from 'react'
import { ActivityIndicator, Pressable, Text, TextInput, View } from 'react-native'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { messageOf, Problem, TabScroll } from '../activity/parts'
import { routeIfSignedOut } from '../api/signedOut'
import { Buttons, CardButton, DeleteButton, Fold, NoteLine, Pill } from '../dispatch/cards/parts'
import { useNewSession } from '../new-session/NewSessionProvider'
import type { PairedServer } from '../servers/store'
import { ActionSheet, type ActionSheetAction } from '../ui/ActionSheet'
import { ConfirmModal } from '../ui/ConfirmModal'
import { ListGroup } from '../ui/ListGroup'
import { NavBar } from '../ui/NavBar'
import { NavBarButton } from '../ui/NavBarButton'
import { LoadErrorState, StateView } from '../ui/StateView'
import { colors, feedback, radii, spacing, themedStyleSheet, typography, useColorScheme } from '../ui/theme'
import { useAppActive } from '../ui/useAppActive'
import { addTodo, deleteTodo, doneTodo, editTodo, moveTodo, readTodos, reopenTodo } from './api'
import {
  actionsOf,
  draftProblem,
  editable,
  editRequest,
  grouped,
  joined,
  lineOf,
  markWord,
  projectChoices,
  split,
  startPreset,
  type Group,
  type Heading,
  type Todo
} from './model'

const REFRESH_MS = 4000

export function TodoScreen({ server, multipleServers }: { server: PairedServer; multipleServers: boolean }) {
  useColorScheme()
  const router = useRouter()
  const insets = useSafeAreaInsets()
  const focused = useIsFocused()
  const appActive = useAppActive()
  const newSession = useNewSession()
  const [placing, setPlacing] = useState<Todo | null>(null)
  const [problem, setProblem] = useState('')
  const list = useQuery({
    queryKey: ['todos', server.id],
    queryFn: () => readTodos(server),
    refetchInterval: focused && appActive ? REFRESH_MS : false,
    retry: 1,
    meta: { serverId: server.id }
  })
  const projects = list.data?.projects ?? []
  const groups = list.data ? grouped(list.data) : []
  const open = list.data?.items.filter((t) => t.state !== 'done').length ?? 0

  const start = (todo: Todo) => {
    setProblem('')
    const preset = startPreset(server.id, todo)
    if (preset) newSession.open(preset)
    else setPlacing(todo)
  }

  // An item with no project yet moves to the one picked, so its session and the list agree on where it is.
  const startIn = async (todo: Todo, project: string) => {
    let moved: Todo
    try {
      moved = await moveTodo(server, todo.id, project)
    } catch (error) {
      if (!routeIfSignedOut(error, server.id)) setProblem(`Could not move ${todo.label}: ${messageOf(error)}`)
      return
    }
    await list.refetch().catch(() => {})
    const preset = startPreset(server.id, moved, project)
    if (preset) newSession.open(preset)
  }

  const places: ActionSheetAction[] = placing
    ? projects.map((h) => ({ label: h.name, status: h.machine, icon: FolderGit2, closeBeforePress: true, onPress: () => void startIn(placing, h.id) }))
    : []

  const body = () => {
    if (!list.data && list.isPending) return <StateView loading title="Reading the To do list" />
    if (!list.data) return <LoadErrorState message={messageOf(list.error)} onRetry={() => void list.refetch()} />
    return (
      <TabScroll bottom={insets.bottom + spacing.xl} refresh={list.refetch}>
        <AddBox server={server} projects={projects} reload={list.refetch} />
        <Problem text={list.isError ? `Not updating: ${messageOf(list.error)}` : null} />
        <Problem text={list.data.stopped ? 'Everything is stopped, so nothing starts until you resume.' : null} />
        <Problem text={problem || null} />
        {groups.length === 0 ? (
          <StateView icon={ListTodo} title="Nothing to do yet" message="Add what you want done, in a project or with no project yet. Start it as a session when you are ready." />
        ) : (
          groups.map((group) => <Section key={group.key} group={group} projects={projects} server={server} reload={list.refetch} onStart={start} />)
        )}
      </TabScroll>
    )
  }

  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        leading={<NavBarButton icon={ChevronLeft} accessibilityLabel="Back" onPress={() => (router.canGoBack() ? router.back() : router.replace('/'))} />}
        title="To do"
        subtitle={[open > 0 && `${open} open`, multipleServers && server.machine].filter(Boolean).join(' · ') || undefined}
      />
      <View style={styles.fill}>{body()}</View>
      <ActionSheet
        visible={placing !== null}
        title={placing ? `Which project for ${placing.label}?` : undefined}
        message={projects.length ? 'The item moves there and its session starts there.' : 'Yardbell has no projects yet. Add one in Yardbell on your computer first.'}
        actions={places}
        onClose={() => setPlacing(null)}
      />
    </View>
  )
}

function AddBox({ server, projects, reload }: { server: PairedServer; projects: Heading[]; reload: () => Promise<unknown> }) {
  useColorScheme()
  const [text, setText] = useState('')
  const [project, setProject] = useState<string | null>(null)
  const [picking, setPicking] = useState(false)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState('')
  const blocked = draftProblem(text)
  const chosen = projects.find((h) => h.id === project)
  const add = async () => {
    if (blocked || busy) return
    setBusy(true)
    setProblem('')
    try {
      await addTodo(server, { ...(chosen ? { project: chosen.id } : {}), ...split(text) })
      setText('')
    } catch (error) {
      if (!routeIfSignedOut(error, server.id)) setProblem(`Could not add it: ${messageOf(error)}`)
    }
    await reload().catch(() => {})
    setBusy(false)
  }
  const pick = (id: string | null) => ({ label: id ? (projects.find((h) => h.id === id)?.name ?? id) : 'No project yet', checked: project === id, onPress: () => setProject(id) })
  return (
    <View style={styles.add}>
      <View style={styles.compose}>
        <TextInput
          value={text}
          onChangeText={setText}
          multiline
          placeholder="Add a to do. The first line is the title."
          placeholderTextColor={colors.textMuted}
          selectionColor={colors.accentBlue}
          accessibilityLabel="Add a to do"
          editable={!busy}
          style={styles.input}
        />
        <Pressable
          onPress={() => void add()}
          disabled={Boolean(blocked) || busy}
          hitSlop={6}
          accessibilityRole="button"
          accessibilityLabel="Add"
          accessibilityHint={blocked ?? undefined}
          accessibilityState={{ disabled: Boolean(blocked) || busy, busy }}
          style={({ pressed }) => [styles.send, (Boolean(blocked) || busy) && styles.sendOff, pressed && styles.pressed]}
        >
          {busy ? <ActivityIndicator size="small" color={colors.bgBase} /> : <ArrowUp size={18} color={colors.bgBase} strokeWidth={2.4} />}
        </Pressable>
      </View>
      <Pressable
        onPress={() => setPicking(true)}
        accessibilityRole="button"
        accessibilityLabel={`Project for the new item, ${chosen?.name ?? 'No project yet'}`}
        style={({ pressed }) => [styles.where, pressed && styles.pressed]}
      >
        <FolderGit2 size={14} color={colors.textSecondary} strokeWidth={2} />
        <Text style={styles.whereText} numberOfLines={1}>
          {chosen ? `In ${chosen.name}${chosen.machine ? ` · ${chosen.machine}` : ''}` : 'No project yet'}
        </Text>
      </Pressable>
      {text.trim() && blocked ? <NoteLine text={blocked} tone="warn" /> : null}
      {problem ? <NoteLine text={problem} tone="error" /> : null}
      <ActionSheet visible={picking} title="Project for the new item" actions={[pick(null), ...projects.map((h) => pick(h.id))]} onClose={() => setPicking(false)} />
    </View>
  )
}

type ItemProps = { projects: Heading[]; server: PairedServer; reload: () => Promise<unknown>; onStart: (todo: Todo) => void }

function Section({ group, ...rest }: ItemProps & { group: Group }) {
  useColorScheme()
  const item = (todo: Todo) => <Item key={todo.id} todo={todo} {...rest} />
  return (
    <View style={styles.section}>
      <View style={styles.heading}>
        <Text style={styles.headingText} numberOfLines={1}>
          {group.name}
        </Text>
        {group.heading ? <Pill badge={{ label: markWord(group.heading.mode), tone: 'muted' }} /> : null}
        {group.heading?.machine ? (
          <Text style={styles.headingMachine} numberOfLines={1}>
            {group.heading.machine}
          </Text>
        ) : null}
      </View>
      {group.open.length > 0 ? <ListGroup surface="page">{group.open.map(item)}</ListGroup> : null}
      {group.done.length > 0 ? (
        <Fold summary={`Done (${group.done.length})`}>
          <ListGroup surface="page">{group.done.map(item)}</ListGroup>
        </Fold>
      ) : null}
    </View>
  )
}

function Item({ todo, projects, server, reload, onStart }: ItemProps & { todo: Todo }) {
  useColorScheme()
  const router = useRouter()
  const [editing, setEditing] = useState(false)
  const [deleting, setDeleting] = useState(false)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState('')
  const line = lineOf(todo)
  const actions = actionsOf(todo)
  const s = todo.started
  const act = async (work: () => Promise<unknown>, failed: string) => {
    setBusy(true)
    setProblem('')
    try {
      await work()
    } catch (error) {
      if (!routeIfSignedOut(error, server.id)) setProblem(`${failed}: ${messageOf(error)}`)
    }
    await reload().catch(() => {})
    setBusy(false)
  }
  const remove = () => {
    setDeleting(false)
    void act(() => deleteTodo(server, todo.id), `Could not delete ${todo.label}`)
  }
  const openSession = () =>
    s?.machine && s.session && router.push(`/session/${encodeURIComponent(server.id)}/${encodeURIComponent(s.machine)}/${encodeURIComponent(s.session)}` as never)
  if (editing) return <Editor todo={todo} projects={projects} server={server} reload={reload} onClose={() => setEditing(false)} />
  return (
    <View style={styles.item}>
      <View style={styles.itemHead}>
        <View style={styles.main}>
          <Pressable
            onPress={() => setEditing(true)}
            disabled={!editable(todo) || busy}
            accessibilityRole={editable(todo) ? 'button' : undefined}
            accessibilityLabel={editable(todo) ? `Edit ${todo.label}, ${todo.title}` : undefined}
            style={({ pressed }) => [styles.words, pressed && styles.pressed]}
          >
            <View style={styles.titleRow}>
              <Text style={[styles.title, todo.state === 'done' && styles.titleDone]} numberOfLines={3}>
                {todo.title}
              </Text>
              <Text style={styles.number}>{todo.label}</Text>
            </View>
            {todo.notes ? (
              <Text style={styles.notes} numberOfLines={4}>
                {todo.notes}
              </Text>
            ) : null}
          </Pressable>
          {todo.gone && todo.project ? <Text style={styles.line}>{`Was in ${todo.project}`}</Text> : null}
          {line ? <Text style={[styles.line, todo.note && todo.state === 'open' && styles.lineWarn]}>{line}</Text> : null}
        </View>
        <View style={styles.trash}>
          <DeleteButton label={`Delete ${todo.label}`} disabled={busy} onPress={() => setDeleting(true)} />
        </View>
      </View>
      {actions.length > 0 ? (
        <Buttons>
          {actions.includes('start') ? <CardButton label="Start a session" icon={SquareTerminal} primary disabled={busy} onPress={() => onStart(todo)} /> : null}
          {actions.includes('session') ? <CardButton label="Session" icon={SquareTerminal} onPress={openSession} /> : null}
          {actions.includes('done') ? (
            <CardButton label="Done" icon={Check} busy={busy} disabled={busy} onPress={() => void act(() => doneTodo(server, todo.id), `Could not finish ${todo.label}`)} />
          ) : null}
          {actions.includes('again') ? <CardButton label="Start again" icon={RotateCcw} primary disabled={busy} onPress={() => onStart(todo)} /> : null}
          {actions.includes('move') ? <CardButton label="Move to…" icon={FolderInput} disabled={busy} onPress={() => setEditing(true)} /> : null}
          {actions.includes('back') ? (
            <CardButton label="Put back" icon={Undo2} busy={busy} disabled={busy} onPress={() => void act(() => reopenTodo(server, todo.id), `Could not put back ${todo.label}`)} />
          ) : null}
        </Buttons>
      ) : null}
      {problem ? <NoteLine text={problem} tone="error" /> : null}
      <ConfirmModal
        visible={deleting}
        title={`Delete ${todo.label}?`}
        message={`"${todo.title}" leaves the To do list.${todo.state === 'started' ? ' Its session or run goes on.' : ''}`}
        confirmLabel="Delete"
        destructive
        onConfirm={remove}
        onCancel={() => setDeleting(false)}
      />
    </View>
  )
}

function Editor({ todo, projects, server, reload, onClose }: { todo: Todo; projects: Heading[]; server: PairedServer; reload: () => Promise<unknown>; onClose: () => void }) {
  useColorScheme()
  const [opened] = useState(() => ({ text: joined(todo), project: todo.project ?? null }))
  const [text, setText] = useState(opened.text)
  const [project, setProject] = useState<string | null>(opened.project)
  const [picking, setPicking] = useState(false)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState('')
  const blocked = draftProblem(text)
  const choices = projectChoices(projects, todo.project)
  const chosen = choices.find((c) => c.id === project)
  const save = async () => {
    if (blocked || busy) return
    setBusy(true)
    setProblem('')
    try {
      await editTodo(server, editRequest(todo, text, project, opened))
    } catch (error) {
      if (!routeIfSignedOut(error, server.id)) setProblem(`Could not save ${todo.label}: ${messageOf(error)}`)
      setBusy(false)
      return
    }
    await reload().catch(() => {})
    onClose()
  }
  return (
    <View style={styles.item}>
      <TextInput
        value={text}
        onChangeText={setText}
        multiline
        autoFocus
        placeholder="The first line is the title."
        placeholderTextColor={colors.textMuted}
        selectionColor={colors.accentBlue}
        accessibilityLabel={`Edit ${todo.label}`}
        editable={!busy}
        style={[styles.input, styles.editInput]}
      />
      <Pressable
        onPress={() => setPicking(true)}
        disabled={busy}
        accessibilityRole="button"
        accessibilityLabel={`Project of ${todo.label}, ${chosen?.label ?? 'No project yet'}`}
        style={({ pressed }) => [styles.where, pressed && styles.pressed]}
      >
        <FolderGit2 size={14} color={colors.textSecondary} strokeWidth={2} />
        <Text style={styles.whereText} numberOfLines={1}>
          {chosen?.id ? `In ${chosen.label}${chosen.machine ? ` · ${chosen.machine}` : ''}` : 'No project yet'}
        </Text>
      </Pressable>
      <Buttons>
        <CardButton label="Cancel" disabled={busy} onPress={onClose} />
        <CardButton label="Save" icon={Check} primary busy={busy} disabled={Boolean(blocked) || busy} onPress={() => void save()} />
      </Buttons>
      {text.trim() && blocked ? <NoteLine text={blocked} tone="warn" /> : null}
      {problem ? <NoteLine text={problem} tone="error" /> : null}
      <ActionSheet
        visible={picking}
        title={`Project for ${todo.label}`}
        actions={choices.map((c) => ({ label: c.label, status: c.machine, checked: project === c.id, onPress: () => setProject(c.id) }))}
        onClose={() => setPicking(false)}
      />
    </View>
  )
}

const styles = themedStyleSheet(() => ({
  screen: { flex: 1, backgroundColor: colors.bgBase },
  fill: { flex: 1 },
  pressed: { opacity: feedback.pressedOpacity },
  add: { gap: spacing.sm, marginBottom: spacing.md },
  compose: { flexDirection: 'row', alignItems: 'flex-end', gap: spacing.sm },
  editInput: { flex: 0, alignSelf: 'stretch' },
  input: {
    flex: 1,
    minHeight: 48,
    maxHeight: 180,
    borderRadius: radii.control,
    backgroundColor: colors.bgPanel,
    color: colors.textPrimary,
    fontSize: 16,
    lineHeight: 21,
    paddingHorizontal: spacing.lg,
    paddingTop: 13,
    paddingBottom: 13,
    textAlignVertical: 'top'
  },
  send: { width: 40, height: 40, marginBottom: 4, borderRadius: radii.pill, backgroundColor: colors.textPrimary, alignItems: 'center', justifyContent: 'center' },
  sendOff: { opacity: feedback.disabledOpacity },
  where: { flexDirection: 'row', alignItems: 'center', gap: spacing.xs, alignSelf: 'flex-start', paddingVertical: spacing.xs, paddingHorizontal: spacing.xs },
  whereText: { fontSize: 13, color: colors.textSecondary },
  section: { gap: spacing.sm, marginTop: spacing.md },
  heading: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm, paddingHorizontal: spacing.xs },
  headingText: { flexShrink: 1, fontSize: 15, fontWeight: '600', color: colors.textPrimary },
  headingMachine: { flexShrink: 1, fontSize: typography.metaSize, color: colors.textMuted },
  item: { gap: spacing.sm, paddingHorizontal: spacing.lg, paddingVertical: spacing.md },
  itemHead: { flexDirection: 'row', alignItems: 'flex-start', gap: spacing.sm },
  main: { flex: 1, minWidth: 0, gap: 2 },
  words: { gap: 2 },
  titleRow: { flexDirection: 'row', alignItems: 'baseline', gap: spacing.sm },
  title: { flexShrink: 1, fontSize: 15, lineHeight: 20, fontWeight: '600', color: colors.textPrimary },
  titleDone: { color: colors.textSecondary, textDecorationLine: 'line-through' },
  number: { fontSize: typography.metaSize, color: colors.textMuted, fontVariant: ['tabular-nums'] },
  notes: { fontSize: 14, lineHeight: 19, color: colors.textSecondary },
  line: { fontSize: 12, lineHeight: 17, color: colors.textMuted },
  lineWarn: { color: colors.statusAmber },
  trash: { marginRight: -spacing.sm }
}))
