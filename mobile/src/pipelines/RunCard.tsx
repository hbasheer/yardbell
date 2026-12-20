import type { ReactNode } from 'react'
import { Linking, Pressable, Text, View } from 'react-native'
import { Markdown } from '../markdown'
import { colors, feedback, radii, spacing, themedStyleSheet, typography, useColorScheme } from '../ui/theme'
import type { Card } from './model'
import { cardParts, pullWords, type PullWords } from './screenModel'

const toneOf = (tone: PullWords['tone']) =>
  tone === 'ok' ? colors.statusGreen : tone === 'warn' ? colors.statusAmber : tone === 'bad' ? colors.statusRed : colors.textSecondary

export function RunCard({ card, followUps }: { card: Card; followUps?: ReactNode }) {
  useColorScheme()
  const pull = card.pull ? pullWords(card.pull) : null
  return (
    <View style={styles.card}>
      {cardParts(card).map((part) => (
        <View key={part.id} style={styles.part}>
          <Text style={styles.title} accessibilityRole="header">
            {part.title}
          </Text>
          {part.lines.map((line, at) => (
            <View key={at} style={styles.line}>
              {part.lines.length > 1 || part.id === 'check' ? <Text style={styles.bullet}>•</Text> : null}
              <View style={styles.words}>
                <Markdown text={line.text} />
                {line.step ? <Text style={styles.small}>{line.step}</Text> : null}
              </View>
            </View>
          ))}
          {part.lines.length ? null : <Text style={[styles.note, part.warn && styles.warn]}>{part.note}</Text>}
        </View>
      ))}
      {followUps}
      {pull ? (
        <View style={styles.part}>
          <Text style={styles.title} accessibilityRole="header">
            {card.pull?.forge === 'gitlab' ? 'Merge request' : 'Pull request'}
          </Text>
          <Pressable
            onPress={() => void Linking.openURL(card.pull!.url).catch(() => {})}
            accessibilityRole="link"
            accessibilityLabel={`${pull.ref}, ${pull.word}${pull.risk ? `, ${pull.risk}` : ''}`}
            hitSlop={6}
            style={({ pressed }) => [styles.pull, pressed && styles.pressed]}
          >
            <Text style={styles.ref}>{pull.ref}</Text>
            <Text style={[styles.mark, { color: toneOf(pull.tone), borderColor: toneOf(pull.tone) }]}>{pull.word}</Text>
            {pull.risk ? <Text style={[styles.mark, { color: toneOf(pull.riskTone), borderColor: toneOf(pull.riskTone) }]}>{pull.risk}</Text> : null}
          </Pressable>
          {pull.why ? <Text style={styles.small}>{pull.why}</Text> : null}
        </View>
      ) : null}
    </View>
  )
}

const styles = themedStyleSheet(() => ({
  card: { gap: spacing.md },
  part: { gap: spacing.xs },
  title: { fontSize: typography.metaSize, fontWeight: '600', color: colors.textSecondary },
  line: { flexDirection: 'row', gap: spacing.sm },
  bullet: { fontSize: typography.bodySize, lineHeight: 21, color: colors.textMuted },
  words: { flex: 1, minWidth: 0 },
  small: { fontSize: typography.metaSize, lineHeight: 17, color: colors.textMuted },
  note: { fontSize: typography.bodySize, lineHeight: 20, color: colors.textSecondary },
  warn: { color: colors.statusAmber },
  pull: { flexDirection: 'row', flexWrap: 'wrap', alignItems: 'center', gap: spacing.sm },
  ref: { fontSize: typography.bodySize, fontWeight: '600', color: colors.textPrimary, textDecorationLine: 'underline' },
  mark: { paddingHorizontal: 7, paddingVertical: 2, borderWidth: 1, borderRadius: radii.pill, fontSize: 11, fontWeight: '600', overflow: 'hidden' },
  pressed: { opacity: feedback.pressedOpacity }
}))
