import { useQuery } from '@tanstack/react-query'
import { useIsFocused, useRouter } from 'expo-router'
import { ChevronLeft, ListFilter, Search } from 'lucide-react-native'
import { useEffect, useState } from 'react'
import { View } from 'react-native'
import { useSafeAreaInsets } from 'react-native-safe-area-context'
import type { PairedServer } from '../servers/store'
import { useServerState } from '../state/useServerState'
import { NavBar } from '../ui/NavBar'
import { NavBarButton } from '../ui/NavBarButton'
import { SearchField } from '../ui/SearchField'
import { colors, spacing, themedStyleSheet, useColorScheme } from '../ui/theme'
import { useAppActive } from '../ui/useAppActive'
import { readPlaces } from './api'
import { FilterSheet } from './FilterSheet'
import { LogTab } from './LogTab'
import { filtersOn, NO_FILTER, type Filter } from './model'

const TYPED_MS = 300

export function ActivityScreen({ server, multipleServers }: { server: PairedServer; multipleServers: boolean }) {
  useColorScheme()
  const router = useRouter()
  const insets = useSafeAreaInsets()
  const focused = useIsFocused()
  const appActive = useAppActive()
  const { state } = useServerState(server)
  const [filter, setFilter] = useState<Filter>(NO_FILTER)
  const [typed, setTyped] = useState('')
  const [searching, setSearching] = useState(false)
  const [filtering, setFiltering] = useState(false)
  const places = useQuery({
    queryKey: ['activity', server.id, 'places'],
    queryFn: () => readPlaces(server),
    enabled: filtering,
    meta: { serverId: server.id }
  })
  useEffect(() => {
    const later = setTimeout(() => setFilter((f) => (f.text === typed ? f : { ...f, text: typed })), TYPED_MS)
    return () => clearTimeout(later)
  }, [typed])

  const toggleSearch = () => {
    if (searching) setTyped('')
    setSearching(!searching)
  }
  const clear = () => {
    setTyped('')
    setFilter({ ...NO_FILTER, all: filter.all })
  }

  return (
    <View style={[styles.screen, { paddingTop: insets.top }]}>
      <NavBar
        leading={<NavBarButton icon={ChevronLeft} accessibilityLabel="Back" onPress={() => (router.canGoBack() ? router.back() : router.replace('/'))} />}
        title="Activity"
        subtitle={multipleServers ? server.machine : undefined}
        trailing={
          <>
            <NavBarButton icon={Search} accessibilityLabel="Search the log" active={searching} onPress={toggleSearch} />
            <NavBarButton
              icon={ListFilter}
              accessibilityLabel="Filter the log"
              onPress={() => setFiltering(true)}
              badge={{ count: filtersOn(filter), color: colors.accentBlue }}
            />
          </>
        }
      />
      {searching ? (
        <View style={styles.search}>
          <SearchField value={typed} onChangeText={setTyped} placeholder="Search the log" autoFocus onClear={() => setTyped('')} />
        </View>
      ) : null}
      <View style={styles.fill}>
        <LogTab server={server} state={state} filter={filter} onClear={clear} poll={focused && appActive} bottom={insets.bottom + spacing.xl} />
      </View>
      <FilterSheet visible={filtering} filter={filter} places={places.data} onChange={setFilter} onClose={() => setFiltering(false)} />
    </View>
  )
}

const styles = themedStyleSheet(() => ({
  screen: { flex: 1, backgroundColor: colors.bgBase },
  fill: { flex: 1 },
  search: { paddingHorizontal: spacing.lg, paddingTop: spacing.sm }
}))
