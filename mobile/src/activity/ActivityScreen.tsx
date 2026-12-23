import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useIsFocused, useRouter } from 'expo-router'
import { ChevronLeft, ListFilter, MoreHorizontal, Search, Trash2 } from 'lucide-react-native'
import { useEffect, useRef, useState } from 'react'
import { View, type HostInstance } from 'react-native'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import { routeIfSignedOut } from '../api/signedOut'
import { NoticeBanner } from '../changes/NoticeBanner'
import type { Notice } from '../changes/useChangesActions'
import { Segmented, type Segment } from '../inbox/Segmented'
import type { PairedServer } from '../servers/store'
import { useServerState } from '../state/useServerState'
import type { ActionSheetAction } from '../ui/ActionSheet'
import { ConfirmModal } from '../ui/ConfirmModal'
import { NavBar } from '../ui/NavBar'
import { NavBarButton } from '../ui/NavBarButton'
import { PullDownMenu } from '../ui/PullDownMenu'
import { SearchField } from '../ui/SearchField'
import { colors, spacing, themedStyleSheet, useColorScheme } from '../ui/theme'
import { useAppActive } from '../ui/useAppActive'
import { deleteLog, readMonths, readPlaces } from './api'
import { DeleteSheet } from './DeleteSheet'
import { DeployStepsTab } from './DeployStepsTab'
import { FilterSheet } from './FilterSheet'
import { LogTab } from './LogTab'
import { cannotDelete, deleteConfirm, deletedText, filtersOn, NO_FILTER, type Filter, type Months } from './model'
import { NumbersTab } from './NumbersTab'
import { messageOf } from './parts'
import { ShippedTab } from './ShippedTab'

const TYPED_MS = 300
const NOTICE_MS = 6000

type Tab = 'shipped' | 'log' | 'numbers' | 'deploy-steps'
const TABS: Segment<Tab>[] = [
  { id: 'shipped', label: 'Shipped' },
  { id: 'log', label: 'Log' },
  { id: 'numbers', label: 'Numbers' },
  { id: 'deploy-steps', label: 'Deploy steps' }
]

export function ActivityScreen({ server, multipleServers }: { server: PairedServer; multipleServers: boolean }) {
  useColorScheme()
  const router = useRouter()
  const insets = useSafeAreaInsets()
  const focused = useIsFocused()
  const appActive = useAppActive()
  const queryClient = useQueryClient()
  const { state } = useServerState(server)
  const [tab, setTab] = useState<Tab>('shipped')
  const [filter, setFilter] = useState<Filter>(NO_FILTER)
  const [typed, setTyped] = useState('')
  const [searching, setSearching] = useState(false)
  const [filtering, setFiltering] = useState(false)
  const [moreOpen, setMoreOpen] = useState(false)
  const [picking, setPicking] = useState(false)
  const [asked, setAsked] = useState<{ before: string | null; months: Months } | null>(null)
  const [confirming, setConfirming] = useState(false)
  const [notice, setNotice] = useState<Notice | null>(null)
  const [reloads, setReloads] = useState(0)
  const moreRef = useRef<HostInstance>(null)
  const places = useQuery({
    queryKey: ['activity', server.id, 'places'],
    queryFn: () => readPlaces(server),
    enabled: filtering,
    meta: { serverId: server.id }
  })
  const months = useQuery({
    queryKey: ['activity', server.id, 'months'],
    queryFn: () => readMonths(server),
    retry: 1,
    meta: { serverId: server.id }
  })
  useEffect(() => {
    const later = setTimeout(() => setFilter((f) => (f.text === typed ? f : { ...f, text: typed })), TYPED_MS)
    return () => clearTimeout(later)
  }, [typed])
  useEffect(() => {
    if (notice?.kind !== 'info') return
    const later = setTimeout(() => setNotice(null), NOTICE_MS)
    return () => clearTimeout(later)
  }, [notice])

  const toggleSearch = () => {
    if (searching) setTyped('')
    setSearching(!searching)
  }
  const clear = () => {
    setTyped('')
    setFilter({ ...NO_FILTER, all: filter.all })
  }
  const ask = (before: string | null) => {
    if (!months.data) return
    setAsked({ before, months: months.data })
    setConfirming(true)
  }
  const remove = async (before: string | null) => {
    try {
      const done = await deleteLog(server, before)
      setNotice({ kind: 'info', text: deletedText(done.entries) })
    } catch (error) {
      if (routeIfSignedOut(error, server.id)) return
      setNotice({ kind: 'error', text: `Could not delete the log: ${messageOf(error)}` })
    }
    queryClient.resetQueries({ queryKey: ['activity', server.id] }).catch(() => {})
    setReloads((n) => n + 1)
  }
  const hints = cannotDelete(months.data, months.error?.message)
  const deletes: ActionSheetAction[] = [
    {
      label: 'Delete old entries…',
      icon: Trash2,
      destructive: true,
      disabled: hints.old !== null,
      hint: hints.old ?? undefined,
      closeBeforePress: true,
      onPress: () => setPicking(true)
    },
    {
      label: 'Delete the whole log…',
      icon: Trash2,
      destructive: true,
      disabled: hints.whole !== null,
      hint: hints.whole ?? undefined,
      closeBeforePress: true,
      onPress: () => ask(null)
    }
  ]
  const shared = { server, poll: focused && appActive, bottom: insets.bottom + spacing.xl }

  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        leading={<NavBarButton icon={ChevronLeft} accessibilityLabel="Back" onPress={() => (router.canGoBack() ? router.back() : router.replace('/'))} />}
        title="Activity"
        subtitle={multipleServers ? server.machine : undefined}
        trailing={
          <>
            {tab === 'log' ? (
              <>
                <NavBarButton icon={Search} accessibilityLabel="Search the log" active={searching} onPress={toggleSearch} />
                <NavBarButton
                  icon={ListFilter}
                  accessibilityLabel="Filter the log"
                  onPress={() => setFiltering(true)}
                  badge={{ count: filtersOn(filter), color: colors.accentBlue }}
                />
              </>
            ) : null}
            {tab === 'deploy-steps' ? null : (
              <View ref={moreRef} collapsable={false}>
                <NavBarButton icon={MoreHorizontal} accessibilityLabel="More for the log" active={moreOpen} onPress={() => setMoreOpen(true)} />
              </View>
            )}
          </>
        }
      />
      <Segmented segments={TABS} value={tab} onChange={setTab} />
      {tab === 'log' && searching ? (
        <View style={styles.search}>
          <SearchField value={typed} onChangeText={setTyped} placeholder="Search the log" autoFocus onClear={() => setTyped('')} />
        </View>
      ) : null}
      {notice ? <NoticeBanner notice={notice} onDismiss={() => setNotice(null)} /> : null}
      <View style={styles.fill}>
        {tab === 'shipped' ? <ShippedTab key={reloads} {...shared} /> : null}
        {tab === 'log' ? <LogTab key={reloads} {...shared} state={state} filter={filter} onClear={clear} /> : null}
        {tab === 'numbers' ? <NumbersTab {...shared} /> : null}
        {tab === 'deploy-steps' ? <DeployStepsTab {...shared} /> : null}
      </View>
      <FilterSheet visible={filtering} filter={filter} places={places.data} onChange={setFilter} onClose={() => setFiltering(false)} />
      <PullDownMenu visible={moreOpen} anchorRef={moreRef} groups={[deletes]} onClose={() => setMoreOpen(false)} />
      <DeleteSheet visible={picking} before={months.data?.before ?? []} onPick={ask} onClose={() => setPicking(false)} />
      {asked ? (
        <ConfirmModal
          visible={confirming}
          {...deleteConfirm(asked.before, asked.months)}
          onConfirm={() => void remove(asked.before)}
          onCancel={() => setConfirming(false)}
        />
      ) : null}
    </View>
  )
}

const styles = themedStyleSheet(() => ({
  screen: { flex: 1, backgroundColor: colors.bgBase },
  fill: { flex: 1 },
  search: { paddingHorizontal: spacing.lg, paddingTop: spacing.sm }
}))
