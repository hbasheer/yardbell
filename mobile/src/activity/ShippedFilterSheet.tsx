import { useState } from 'react'
import { Switch, View } from 'react-native'
import { BottomDrawer } from '../ui/BottomDrawer'
import { ListGroup } from '../ui/ListGroup'
import { ListRow } from '../ui/ListRow'
import { SheetHeader } from '../ui/SheetHeader'
import { colors, spacing, themedStyleSheet, useColorScheme } from '../ui/theme'
import { NO_SHIPPED_FILTER, type ShippedFilter } from './model'

const ALL_REPOS = 'All repositories'

type Toggle = 'steps' | 'unreleased'

const TOGGLES: { id: Toggle; title: string; subtitle: string }[] = [
  { id: 'steps', title: 'With deploy steps', subtitle: 'Only pull requests that have deploy steps' },
  { id: 'unreleased', title: 'Not live yet', subtitle: 'Only pull requests that are in no release yet' }
]

export function ShippedFilterSheet({
  visible,
  filter,
  repos,
  onChange,
  onClose
}: {
  visible: boolean
  filter: ShippedFilter
  repos: string[]
  onChange: (filter: ShippedFilter) => void
  onClose: () => void
}) {
  useColorScheme()
  const [picking, setPicking] = useState(false)
  const pick = (repo: string) => {
    onChange({ ...filter, repo })
    setPicking(false)
  }
  const close = () => {
    setPicking(false)
    onClose()
  }

  return (
    <BottomDrawer visible={visible} onClose={close}>
      <SheetHeader
        title={picking ? 'Repository' : 'Filter what shipped'}
        onBack={picking ? { label: 'Back', onPress: () => setPicking(false) } : undefined}
        onClose={picking ? undefined : close}
      />
      {picking ? (
        <ListGroup>
          {['', ...repos].map((repo) => (
            <ListRow key={repo} title={repo || ALL_REPOS} selected={filter.repo === repo} onPress={() => pick(repo)} />
          ))}
        </ListGroup>
      ) : (
        <View style={styles.body}>
          <ListGroup>
            <ListRow key="repo" title="Repository" value={filter.repo || ALL_REPOS} navigates onPress={() => setPicking(true)} />
          </ListGroup>
          <ListGroup>
            {TOGGLES.map((t) => (
              <ListRow
                key={t.id}
                title={t.title}
                subtitle={t.subtitle}
                accessory={
                  <Switch
                    value={filter[t.id]}
                    onValueChange={(on) => onChange({ ...filter, [t.id]: on })}
                    trackColor={{ true: colors.accentBlue }}
                    accessibilityLabel={t.title}
                  />
                }
              />
            ))}
          </ListGroup>
          {filter.repo || filter.steps || filter.unreleased ? (
            <ListGroup>
              <ListRow key="clear" title="Clear the filters" accent onPress={() => onChange({ ...NO_SHIPPED_FILTER, text: filter.text })} />
            </ListGroup>
          ) : null}
        </View>
      )}
    </BottomDrawer>
  )
}

const styles = themedStyleSheet(() => ({
  body: { gap: spacing.md }
}))
