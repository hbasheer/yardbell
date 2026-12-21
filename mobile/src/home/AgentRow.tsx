import { Text } from 'react-native'
import { stateWord, statusOf, type ServerSession, type SessionStatus } from '@/state/views'
import { previewParts } from './presentation'
import { markOf } from '@/mode/model'
import { AgentGlyph } from '@/ui/AgentGlyph'
import { ListRow } from '@/ui/ListRow'
import { colors, spacing, themedStyleSheet, useColorScheme } from '@/ui/theme'

export function stateColor(status: SessionStatus): string {
  if (status === 'needs-you') return colors.agentQuestionText
  if (status === 'stopped') return colors.statusRed
  return colors.textSecondary
}

export function AgentRow({ session, onOpen }: { session: ServerSession; onOpen: (session: ServerSession) => void }) {
  useColorScheme()
  const status = statusOf(session)
  const openable = session.attachable && Boolean(session.tmux)
  const rest = previewParts(session)
  const title = session.folder || session.tmux || session.id
  const mark = markOf(session)
  return (
    <ListRow
      title={title}
      accessibilityLabel={`${title}, ${stateWord(session)}`}
      leading={<AgentGlyph activity={session.activity} stopped={session.stopped} />}
      disabled={!openable}
      onPress={() => onOpen(session)}
      detail={
        <>
          <Text style={styles.preview} numberOfLines={2} ellipsizeMode="tail">
            <Text style={[styles.word, { color: stateColor(status) }]}>{stateWord(session)}</Text>
            {rest ? ` · ${rest}` : ''}
          </Text>
          <Text style={styles.footer} numberOfLines={1} accessibilityHint={mark?.hint}>
            {[mark?.word, session.agent, session.machine].filter(Boolean).join(' · ')}
          </Text>
        </>
      }
    />
  )
}

const styles = themedStyleSheet(() => ({
  preview: { fontSize: 14, lineHeight: 19, color: colors.textSecondary },
  word: { fontWeight: '600' },
  footer: { fontSize: 12, color: colors.textMuted, marginTop: spacing.xxs }
}))
