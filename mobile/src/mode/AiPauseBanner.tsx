import { useQueryClient } from '@tanstack/react-query'
import { CirclePause } from 'lucide-react-native'
import { useState } from 'react'
import { Alert, Pressable, Text, View } from 'react-native'
import type { PairedServer } from '@/servers/store'
import type { AiView } from '@/state/types'
import { stateKey } from '@/state/useServerState'
import { colors, feedback, radii, spacing, themedStyleSheet, useColorScheme } from '@/ui/theme'
import { resumeAi } from './api'
import { pauseBannerOf } from './model'

export function AiPauseBanner({ server, ai }: { server: PairedServer; ai: AiView | null | undefined }) {
  useColorScheme()
  const queryClient = useQueryClient()
  const [busy, setBusy] = useState(false)
  const banner = pauseBannerOf(ai)
  if (!banner) return null
  const resume = async () => {
    setBusy(true)
    try {
      await resumeAi(server)
      await queryClient.refetchQueries({ queryKey: stateKey(server.id) })
    } catch (error) {
      Alert.alert('Could not resume the AI', error instanceof Error ? error.message : String(error))
    } finally {
      setBusy(false)
    }
  }
  return (
    <View style={styles.banner} accessibilityRole="alert" accessibilityLiveRegion="polite">
      <View style={styles.head}>
        <CirclePause size={20} color={colors.statusAmber} strokeWidth={2} />
        <Text style={styles.title}>{banner.title}</Text>
        <Pressable
          onPress={() => void resume()}
          disabled={busy}
          hitSlop={6}
          accessibilityRole="button"
          accessibilityLabel={`Resume the AI on ${server.machine}`}
          accessibilityState={{ disabled: busy, busy }}
          style={({ pressed }) => [styles.resume, (pressed || busy) && styles.pressed]}
        >
          <Text style={styles.resumeText}>Resume the AI</Text>
        </Pressable>
      </View>
    </View>
  )
}

const styles = themedStyleSheet(() => ({
  banner: {
    marginHorizontal: spacing.lg,
    marginVertical: spacing.sm,
    padding: spacing.md,
    borderRadius: radii.control,
    borderWidth: 1,
    borderColor: colors.statusAmber,
    backgroundColor: colors.bgRaised
  },
  head: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm },
  title: { flex: 1, fontSize: 14, lineHeight: 20, fontWeight: '600', color: colors.textPrimary },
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
