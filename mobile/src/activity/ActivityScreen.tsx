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
import { cannotDelete, deleteConfirm, deletedText, filtersOn, NO_FILTER, NO_SHIPPED_FILTER, shippedFiltersOn, type Filter, type Months, type ShippedFilter } from './model'
import { NumbersTab } from './NumbersTab'
import { messageOf } from './parts'
import { ShippedFilterSheet } from './ShippedFilterSheet'
import { ShippedTab } from './ShippedTab'

const TYPED_MS = 300
const NOTICE_MS = 6000

type Tab = 'shipped' | 'log' | 'numbers' | 'deploy-steps'
type Searched = 'shipped' | 'log'
const SEARCH: Record<Searched, { search: string; filter: string }> = {
  shipped: { search: 'Search what shipped', filter: 'Filter what shipped' },
  log: { search: 'Search the log', filter: 'Filter the log' }
}
const NOT_SEARCHING: Record<Searched, boolean> = { shipped: false, log: false }
const NOTHING_TYPED: Record<Searched, string> = { shipped: '', log: '' }

const searchedIn = (tab: Tab): Searched | null => (tab === 'shipped' || tab === 'log' ? tab : null)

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
  const [shipped, setShipped] = useState<ShippedFilter>(NO_SHIPPED_FILTER)
  const [repos, setRepos] = useState<string[]>([])
  const [typed, setTyped] = useState(NOTHING_TYPED)
  const [searching, setSearching] = useState(NOT_SEARCHING)
  const [filtering, setFiltering] = useState<Searched | null>(null)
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
    enabled: filtering === 'log',
    meta: { serverId: server.id }
  })
  const months = useQuery({
    queryKey: ['activity', server.id, 'months'],
    queryFn: () => readMonths(server),
    retry: 1,
    meta: { serverId: server.id }
  })
  useEffect(() => {
    const later = setTimeout(() => {
      setFilter((f) => (f.text === typed.log ? f : { ...f, text: typed.log }))
      setShipped((f) => (f.text === typed.shipped ? f : { ...f, text: typed.shipped }))
    }, TYPED_MS)
    return () => clearTimeout(later)
  }, [typed])
  useEffect(() => {
    if (notice?.kind !== 'info') return
    const later = setTimeout(() => setNotice(null), NOTICE_MS)
    return () => clearTimeout(later)
  }, [notice])

  const searched = searchedIn(tab)
  const type = (on: Searched, text: string) => setTyped((t) => ({ ...t, [on]: text }))
  const toggleSearch = (on: Searched) => {
    if (searching[on]) type(on, '')
    setSearching((s) => ({ ...s, [on]: !s[on] }))
  }
  const clear = () => {
    type('log', '')
    setFilter({ ...NO_FILTER, all: filter.all })
  }
  const clearShipped = () => {
    type('shipped', '')
    setShipped(NO_SHIPPED_FILTER)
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
            {searched ? (
              <>
                <NavBarButton icon={Search} accessibilityLabel={SEARCH[searched].search} active={searching[searched]} onPress={() => toggleSearch(searched)} />
                <NavBarButton
                  icon={ListFilter}
                  accessibilityLabel={SEARCH[searched].filter}
                  onPress={() => setFiltering(searched)}
                  badge={{ count: searched === 'log' ? filtersOn(filter) : shippedFiltersOn(shipped), color: colors.accentBlue }}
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
      {searched && searching[searched] ? (
        <View style={styles.search}>
          <SearchField
            key={searched}
            value={typed[searched]}
            onChangeText={(text) => type(searched, text)}
            placeholder={SEARCH[searched].search}
            autoFocus
            onClear={() => type(searched, '')}
          />
        </View>
      ) : null}
      {notice ? <NoticeBanner notice={notice} onDismiss={() => setNotice(null)} /> : null}
      <View style={styles.fill}>
        {tab === 'shipped' ? <ShippedTab key={reloads} {...shared} filter={shipped} onClear={clearShipped} onRepos={setRepos} /> : null}
        {tab === 'log' ? <LogTab key={reloads} {...shared} state={state} filter={filter} onClear={clear} /> : null}
        {tab === 'numbers' ? <NumbersTab {...shared} /> : null}
        {tab === 'deploy-steps' ? <DeployStepsTab {...shared} /> : null}
      </View>
      <FilterSheet visible={filtering === 'log'} filter={filter} places={places.data} onChange={setFilter} onClose={() => setFiltering(null)} />
      <ShippedFilterSheet visible={filtering === 'shipped'} filter={shipped} repos={repos} onChange={setShipped} onClose={() => setFiltering(null)} />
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
