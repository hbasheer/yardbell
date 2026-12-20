import { OctagonX } from 'lucide-react-native'
import { ActivityIndicator, Pressable, ScrollView, Text, View } from 'react-native'
import type { PairedServer } from '../servers/store'
import type { StopView } from '../state/types'
import { colors, feedback, radii, spacing, themedStyleSheet, useColorScheme } from '../ui/theme'
import { bannerOf } from './model'
import { useStop } from './StopProvider'

export function StopBanner({ server, stop }: { server: PairedServer; stop: StopView | null | undefined }) {
  useColorScheme()
  const { resume, notes, moving } = useStop()
  const doing = moving[server.id]
  const banner = bannerOf(server, { stop, doing, note: notes[server.id] })
  if (!banner) return null
  const resuming = doing === 'resuming'
  return (
    <View style={styles.banner} accessibilityRole="alert" accessibilityLiveRegion="polite">
      <View style={styles.head}>
        {doing === 'stopping' ? <ActivityIndicator size="small" color={colors.statusRed} /> : <OctagonX size={20} color={colors.statusRed} strokeWidth={2} />}
        <Text style={styles.title}>{banner.title}</Text>
        {banner.resume ? (
          <Pressable
            onPress={() => resume(server)}
            disabled={resuming}
            hitSlop={6}
            accessibilityRole="button"
            accessibilityLabel={`Resume ${server.machine}`}
            accessibilityState={{ disabled: resuming, busy: resuming }}
            style={({ pressed }) => [styles.resume, (pressed || resuming) && styles.pressed]}
          >
            <Text style={styles.resumeText}>Resume</Text>
          </Pressable>
        ) : null}
      </View>
      {banner.lines.length ? (
        <ScrollView style={styles.words} nestedScrollEnabled showsVerticalScrollIndicator={false}>
          {banner.lines.map((line) => (
            <Text key={line} style={styles.text}>
              {line}
            </Text>
          ))}
          {banner.failed.map((line) => (
            <Text key={line} style={[styles.text, styles.failed]} selectable>
              {line}
            </Text>
          ))}
        </ScrollView>
      ) : null}
    </View>
  )
}

const styles = themedStyleSheet(() => ({
  banner: {
    gap: spacing.xs,
    marginHorizontal: spacing.lg,
    marginVertical: spacing.sm,
    padding: spacing.md,
    borderRadius: radii.control,
    borderWidth: 1,
    borderColor: colors.statusRed,
    backgroundColor: colors.bgRaised
  },
  head: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm },
  title: { flex: 1, fontSize: 14, lineHeight: 20, fontWeight: '700', color: colors.textPrimary },
  words: { maxHeight: 160 },
  text: { fontSize: 13, lineHeight: 18, marginTop: 2, color: colors.textSecondary },
  failed: { color: colors.statusRed },
  resume: {
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.sm,
    borderRadius: radii.control,
    borderWidth: 1,
    borderColor: colors.choiceBorder,
    backgroundColor: colors.bgBase
  },
  resumeText: { fontSize: 14, fontWeight: '600', color: colors.textPrimary },
  pressed: { opacity: feedback.pressedOpacity }
}))
