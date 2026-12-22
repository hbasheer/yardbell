import { useState } from 'react'
import { Switch, Text, View } from 'react-native'
import { BottomDrawer } from '../ui/BottomDrawer'
import { ListGroup } from '../ui/ListGroup'
import { ListRow } from '../ui/ListRow'
import { SheetHeader } from '../ui/SheetHeader'
import { colors, spacing, themedStyleSheet, useColorScheme } from '../ui/theme'
import { KINDS, NO_FILTER, WHO, type Filter, type Places } from './model'

type Part = 'kind' | 'who' | 'place'

const TITLES: Record<Part, string> = { kind: 'Kind', who: 'Who', place: 'Where' }
const ANY: Record<Part, string> = { kind: 'All kinds', who: 'Anyone', place: 'Everywhere' }
const PARTS: Part[] = ['kind', 'who', 'place']
const KEPT_NOTE = "The log is kept on the computer Yardbell runs on, one file per month, until you delete it. In the web app's Settings, Keep the log for can delete old months by itself."

export function FilterSheet({
  visible,
  filter,
  places,
  onChange,
  onClose
}: {
  visible: boolean
  filter: Filter
  places: Places | undefined
  onChange: (filter: Filter) => void
  onClose: () => void
}) {
  useColorScheme()
  const [picking, setPicking] = useState<Part | null>(null)
  const named = (names: string[] = []): [string, string][] => names.map((name) => [name, name])
  const choices: Record<Part, [string, string][]> = {
    kind: KINDS,
    who: WHO,
    place: [...named(places?.repositories), ...named(places?.machines)]
  }
  const labelOf = (part: Part) => choices[part].find(([id]) => id === filter[part])?.[1] ?? (filter[part] || ANY[part])
  const pick = (part: Part, value: string) => {
    onChange({ ...filter, [part]: value })
    setPicking(null)
  }
  const close = () => {
    setPicking(null)
    onClose()
  }

  return (
    <BottomDrawer visible={visible} onClose={close}>
      <SheetHeader
        title={picking ? TITLES[picking] : 'Filter the log'}
        onBack={picking ? { label: 'Back', onPress: () => setPicking(null) } : undefined}
        onClose={picking ? undefined : close}
      />
      {picking ? (
        <ListGroup>
          {[['', ANY[picking]], ...choices[picking]].map(([id, label]) => (
            <ListRow key={id} title={label} selected={filter[picking] === id} onPress={() => pick(picking, id)} />
          ))}
        </ListGroup>
      ) : (
        <View style={styles.body}>
          <ListGroup>
            {PARTS.map((part) => (
              <ListRow key={part} title={TITLES[part]} value={labelOf(part)} navigates onPress={() => setPicking(part)} />
            ))}
          </ListGroup>
          <ListGroup>
            <ListRow
              key="all"
              title="Show all"
              subtitle="Also entries that say little, such as a session that went idle"
              accessory={
                <Switch
                  value={filter.all}
                  onValueChange={(all) => onChange({ ...filter, all })}
                  trackColor={{ true: colors.accentBlue }}
                  accessibilityLabel="Show all entries"
                />
              }
            />
          </ListGroup>
          {filter.kind || filter.who || filter.place ? (
            <ListGroup>
              <ListRow key="clear" title="Clear the filters" accent onPress={() => onChange({ ...NO_FILTER, text: filter.text, all: filter.all })} />
            </ListGroup>
          ) : null}
          <Text style={styles.note}>{KEPT_NOTE}</Text>
        </View>
      )}
    </BottomDrawer>
  )
}

const styles = themedStyleSheet(() => ({
  body: { gap: spacing.md },
  note: { paddingHorizontal: spacing.sm, fontSize: 12, lineHeight: 17, color: colors.textMuted }
}))
