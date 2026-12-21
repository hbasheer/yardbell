import { useState, type ReactNode, type Ref } from 'react'
import { Pressable, RefreshControl, ScrollView, Text, type ScrollViewInstance } from 'react-native'
import { colors, feedback, spacing, themedStyleSheet, typography, useColorScheme } from '../ui/theme'
import { timeOf } from './model'

// A clock with AM and PM needs more room than one with 24 hours.
const CLOCK_WIDTH = timeOf(new Date().toISOString()).length > 5 ? 56 : 38

export const messageOf = (error: unknown) => (error instanceof Error ? error.message : 'Yardbell did not answer.')

export function TabScroll({ ref, bottom, refresh, children }: { ref?: Ref<ScrollViewInstance>; bottom: number; refresh: () => Promise<unknown>; children: ReactNode }) {
  useColorScheme()
  const [pulling, setPulling] = useState(false)
  const pull = async () => {
    setPulling(true)
    await refresh().catch(() => {})
    setPulling(false)
  }
  return (
    <ScrollView
      ref={ref}
      style={styles.fill}
      contentContainerStyle={[styles.content, { paddingBottom: bottom }]}
      keyboardShouldPersistTaps="handled"
      keyboardDismissMode="on-drag"
      refreshControl={
        <RefreshControl
          refreshing={pulling}
          onRefresh={() => void pull()}
          tintColor={colors.textSecondary}
          colors={[colors.textSecondary]}
          progressBackgroundColor={colors.bgRaised}
        />
      }
    >
      {children}
    </ScrollView>
  )
}

export function Problem({ text }: { text: string | null }) {
  useColorScheme()
  if (!text) return null
  return (
    <Text style={styles.problem} accessibilityRole="alert">
      {text}
    </Text>
  )
}

export function ShowOlder({ busy, onPress }: { busy: boolean; onPress: () => void }) {
  useColorScheme()
  return (
    <Pressable onPress={onPress} disabled={busy} accessibilityRole="button" style={({ pressed }) => [styles.more, pressed && styles.pressed]}>
      <Text style={styles.moreText}>{busy ? 'Reading…' : 'Show older'}</Text>
    </Pressable>
  )
}

export function Clock({ at }: { at: string }) {
  useColorScheme()
  return (
    <Text style={styles.clock} numberOfLines={1}>
      {timeOf(at)}
    </Text>
  )
}

const styles = themedStyleSheet(() => ({
  clock: { minWidth: CLOCK_WIDTH, paddingTop: 2, fontSize: typography.metaSize, color: colors.textMuted, fontVariant: ['tabular-nums'] },
  fill: { flex: 1 },
  content: { paddingHorizontal: spacing.lg, paddingTop: spacing.sm },
  pressed: { opacity: feedback.pressedOpacity },
  problem: { marginTop: spacing.sm, paddingHorizontal: spacing.xs, fontSize: 13, lineHeight: 18, color: colors.statusAmber },
  more: { alignSelf: 'center', minHeight: 44, justifyContent: 'center', paddingHorizontal: spacing.lg, marginTop: spacing.md },
  moreText: { fontSize: 14, fontWeight: '600', color: colors.accentBlue }
}))
