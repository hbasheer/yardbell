import { Text } from 'react-native'
import { GitMerge } from 'lucide-react-native'
import { summaryLines } from '../../now/model'
import { colors, themedStyleSheet, typography, useColorScheme } from '../../ui/theme'
import type { ReadyEvent } from '../types'
import { CardFrame, CardHead, NoteLine } from './parts'

export function ReadyCard({ event }: { event: ReadyEvent }) {
  useColorScheme()
  return (
    <CardFrame>
      <CardHead icon={GitMerge} tint="ok" title="Handed back" where="The AI" />
      {summaryLines(event).map(([label, said]) => (
        <Text key={label} style={styles.text}>
          <Text style={styles.strong}>{`${label}: `}</Text>
          {said}
        </Text>
      ))}
      {event.sent_back?.line ? <NoteLine text={`You sent it back: ${event.sent_back.line}`} tone="muted" /> : null}
    </CardFrame>
  )
}

const styles = themedStyleSheet(() => ({
  text: { fontSize: typography.bodySize, lineHeight: 20, color: colors.textPrimary },
  strong: { fontWeight: '700' }
}))
