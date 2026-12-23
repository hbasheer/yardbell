import { Text } from 'react-native'
import { Bot } from 'lucide-react-native'
import { colors, themedStyleSheet, typography, useColorScheme } from '../../ui/theme'
import { askAnswer } from '../chatModel'
import type { AskEvent } from '../types'
import { CardFrame, CardHead, NoteLine } from './parts'

export function AskCard({ event }: { event: AskEvent }) {
  useColorScheme()
  const lines: [string, string | undefined][] = [['', event.found], ['Advice', event.advice], ['Why', event.why]]
  return (
    <CardFrame>
      {event.about ? <Text style={styles.subject}>{event.about}</Text> : null}
      <CardHead icon={Bot} tint="warn" title={event.question} where="The AI asks" titleLines={0} />
      {lines.map(([label, said]) =>
        said ? (
          <Text key={label || 'found'} style={styles.text}>
            {label ? <Text style={styles.strong}>{`${label}: `}</Text> : null}
            {said}
          </Text>
        ) : null
      )}
      <NoteLine text={askAnswer(event)} tone={event.status === 'answered' ? 'ok' : event.status === 'closed' ? 'muted' : 'warn'} />
    </CardFrame>
  )
}

const styles = themedStyleSheet(() => ({
  subject: { fontSize: typography.metaSize, color: colors.textSecondary },
  text: { fontSize: typography.bodySize, lineHeight: 20, color: colors.textPrimary },
  strong: { fontWeight: '700' }
}))
