import { ExternalLink } from 'lucide-react-native'
import { Linking, Text, View } from 'react-native'
import { DeployStepsOf } from '@/deploy-steps/DeploySteps'
import type { PairedServer } from '@/servers/store'
import type { ServerSession } from '@/state/views'
import { BottomDrawer } from '@/ui/BottomDrawer'
import { ListGroup } from '@/ui/ListGroup'
import { ListRow } from '@/ui/ListRow'
import { SheetHeader } from '@/ui/SheetHeader'
import { colors, spacing, themedStyleSheet, typography, useColorScheme } from '@/ui/theme'
import { detailRows } from './chrome'

type Props = {
  visible: boolean
  server: PairedServer
  session: ServerSession | undefined
  serverAddress: string
  onOpenFailed: (error: unknown) => void
  onClose: () => void
}

export function DetailsSheet({ visible, server, session, serverAddress, onOpenFailed, onClose }: Props) {
  useColorScheme()
  const rows = session ? detailRows(session, serverAddress) : []
  const list = session?.deploy_steps?.list
  const target = session?.tmux ? { machine: session.machine, name: session.tmux } : null
  return (
    <BottomDrawer visible={visible} onClose={onClose}>
      <SheetHeader title="Session details" onClose={onClose} />
      <View style={styles.body}>
        <ListGroup>
          {rows.map((row) => {
            const url = row.url
            return (
              <ListRow
                key={row.key}
                title={row.value}
                wrapTitle
                subtitle={row.label}
                subtitleMono={false}
                accessibilityLabel={`${row.label}, ${row.value}`}
                accessory={url ? <ExternalLink size={16} color={colors.textSecondary} strokeWidth={2} /> : undefined}
                onPress={url ? () => Linking.openURL(url).catch(onOpenFailed) : undefined}
              />
            )
          })}
        </ListGroup>
        {list || target ? (
          <View style={styles.steps}>
            <Text style={styles.heading} accessibilityRole="header">
              Deploy steps
            </Text>
            <DeployStepsOf server={server} id={list} target={target} />
          </View>
        ) : null}
      </View>
    </BottomDrawer>
  )
}

const styles = themedStyleSheet(() => ({
  body: { paddingHorizontal: spacing.lg, paddingBottom: spacing.xl },
  steps: { marginTop: spacing.xl, gap: spacing.sm },
  heading: { fontSize: typography.metaSize, fontWeight: '600', color: colors.textSecondary }
}))
