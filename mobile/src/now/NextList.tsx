import { Pressable, Text, View } from 'react-native'
import { colors, feedback, radii, spacing, themedStyleSheet, typography, useColorScheme } from '@/ui/theme'
import { nextLine, type NextItem } from './model'

type Props = { items: NextItem[]; problem?: string | null; busy: string | null; onStart: (item: NextItem) => void; onSkip: (item: NextItem) => void }

export function NextList({ items, problem, busy, onStart, onSkip }: Props) {
  useColorScheme()
  if (!items.length && !problem) return null
  return (
    <View style={styles.list} accessibilityLabel="Next for the AI">
      <Text style={styles.heading} accessibilityRole="header">
        Next for the AI
        <Text style={styles.count}>{`  ${items.length}`}</Text>
      </Text>
      {problem ? <Text style={styles.problem}>{problem}</Text> : null}
      {items.map((item) => (
        <View key={item.key} style={styles.row}>
          <View style={styles.words}>
            <Text style={styles.title}>{`${item.id} ${item.title}`}</Text>
            <Text style={styles.muted}>{nextLine(item)}</Text>
          </View>
          <View style={styles.buttons}>
            <Pressable
              onPress={() => onStart(item)}
              disabled={busy !== null}
              accessibilityRole="button"
              accessibilityLabel={`Start ${item.id} now`}
              hitSlop={6}
              style={({ pressed }) => [styles.button, pressed && styles.pressed, busy !== null && styles.off]}
            >
              <Text style={styles.link}>Start now</Text>
            </Pressable>
            <Pressable
              onPress={() => onSkip(item)}
              disabled={busy !== null}
              accessibilityRole="button"
              accessibilityLabel={`Not ${item.id}`}
              hitSlop={6}
              style={({ pressed }) => [styles.button, pressed && styles.pressed, busy !== null && styles.off]}
            >
              <Text style={styles.quiet}>Not this one</Text>
            </Pressable>
          </View>
        </View>
      ))}
    </View>
  )
}

const styles = themedStyleSheet(() => ({
  list: { marginTop: spacing.lg, gap: spacing.sm },
  heading: { paddingHorizontal: spacing.xs, fontSize: 15, fontWeight: '600', color: colors.textPrimary },
  count: { fontWeight: '500', color: colors.textMuted, fontVariant: ['tabular-nums'] },
  problem: { paddingHorizontal: spacing.xs, fontSize: 13, color: colors.statusRed },
  row: { gap: spacing.xs, padding: spacing.md, borderRadius: radii.control, backgroundColor: colors.bgRaised },
  words: { gap: 2 },
  title: { fontSize: 14, fontWeight: '600', color: colors.textPrimary },
  muted: { fontSize: typography.metaSize, lineHeight: 17, color: colors.textMuted },
  buttons: { flexDirection: 'row', gap: spacing.md },
  button: { minHeight: 44, justifyContent: 'center', paddingHorizontal: spacing.sm },
  link: { fontSize: 14, fontWeight: '600', color: colors.accentBlue },
  quiet: { fontSize: 14, fontWeight: '600', color: colors.textSecondary },
  pressed: { opacity: feedback.pressedOpacity },
  off: { opacity: feedback.disabledOpacity }
}))
