import { OctagonX, type LucideIcon } from 'lucide-react-native'
import type { ReactNode, RefObject } from 'react'
import { Pressable, Text, View, type HostInstance } from 'react-native'
import { useStop } from '@/stop/StopProvider'
import { colors, radii, spacing, themedStyleSheet, useColorScheme } from '@/ui/theme'

export function HomeHeader({ title, children }: { title: string; children?: ReactNode }) {
  useColorScheme()
  const stop = useStop()
  return (
    <View style={styles.header}>
      <Text style={styles.title} numberOfLines={1} accessibilityRole="header">
        {title}
      </Text>
      <View style={styles.actions}>
        <HeaderIconButton icon={OctagonX} label="Stop all agents" tint={colors.statusRed} onPress={() => stop.ask()} />
        {children}
      </View>
    </View>
  )
}

export const HeaderIconButton = ({
  icon: Icon,
  label,
  onPress,
  active = false,
  tint,
  anchorRef
}: {
  icon: LucideIcon
  label: string
  onPress: () => void
  active?: boolean
  tint?: string
  anchorRef?: RefObject<HostInstance | null>
}) => {
  useColorScheme()
  return (
    <Pressable
      ref={anchorRef}
      accessibilityRole="button"
      accessibilityLabel={label}
      onPress={onPress}
      style={({ pressed }) => [styles.button, (pressed || active) && styles.buttonActive]}
    >
      <Icon size={21} color={tint ?? colors.textSecondary} strokeWidth={2} />
    </Pressable>
  )
}

const styles = themedStyleSheet(() => ({
  header: {
    minHeight: 44,
    flexDirection: 'row',
    alignItems: 'center',
    paddingLeft: spacing.lg + spacing.xs,
    paddingRight: spacing.sm
  },
  title: { flex: 1, fontSize: 22, fontWeight: '700', letterSpacing: -0.4, color: colors.textPrimary },
  actions: { flexDirection: 'row', alignItems: 'center' },
  button: { width: 44, height: 44, borderRadius: radii.control, alignItems: 'center', justifyContent: 'center' },
  buttonActive: { backgroundColor: colors.bgRaised }
}))
