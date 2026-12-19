import { ChevronRight } from 'lucide-react-native'
import { useState } from 'react'
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native'
import { colors, feedback, radii, spacing, themedStyleSheet, useColorScheme } from '../../ui/theme'
import { apart, earlierLine, lineKey, lineLabel, lineTitle, stageLabel, strip } from '../progress'
import type { Progress, SessionEvent, Stage } from '../types'
import type { Tone } from './model'
import { Fold, toneColor } from './parts'

type Standing = Progress['state']
type Opener = (line: Progress) => (() => void) | undefined

function standingColor(state: Standing): string {
  switch (state) {
    case 'blocked':
      return colors.statusAmber
    case 'failed':
      return colors.statusRed
    case 'working':
    case 'done':
      return colors.statusGreen
    default:
      return colors.textMuted
  }
}

function wordColor(state: Standing): string {
  if (state === 'working') return colors.textPrimary
  return state === 'blocked' || state === 'failed' ? standingColor(state) : colors.textMuted
}

function markColor(stage: Stage, standing: Standing): string {
  if (stage.state === 'done') return colors.statusGreen
  if (stage.state === 'failed') return colors.statusRed
  if (stage.state === 'next') return colors.translucentFill
  return standing === 'blocked' ? colors.statusAmber : colors.textSecondary
}

export function StageBar({ stages, standing, labels = false }: { stages: Stage[]; standing: Standing; labels?: boolean }) {
  return (
    <View accessible accessibilityLabel={`Steps. ${stages.map(stageLabel).join(', ')}`}>
      <Stages stages={stages} standing={standing} labels={labels} />
    </View>
  )
}

function Stages({ stages, standing, labels }: { stages: Stage[]; standing: Standing; labels: boolean }) {
  useColorScheme()
  return (
    <View style={styles.bar} accessibilityElementsHidden importantForAccessibility="no-hide-descendants">
      {stages.map((stage, at) => (
        <View key={at} style={styles.stage}>
          <View style={[styles.mark, { backgroundColor: markColor(stage, standing) }]} />
          {labels ? (
            <Text style={[styles.name, stage.state === 'now' && styles.nameNow, stage.state === 'failed' && styles.nameFailed]} numberOfLines={2}>
              {stage.name}
            </Text>
          ) : null}
        </View>
      ))}
    </View>
  )
}

export function GroupBar({ parts }: { parts: { text: string; tone: Tone }[] }) {
  useColorScheme()
  if (!parts.length) return null
  return (
    <View style={styles.bar} accessible accessibilityLabel={`Sessions. ${parts.map((part) => part.text).join(', ')}`}>
      {parts.map((part, at) => (
        <View key={at} style={[styles.stage, styles.mark, { backgroundColor: part.tone === 'muted' ? colors.textSecondary : toneColor(part.tone) }]} />
      ))}
    </View>
  )
}

export function ProgressLine({ line, labels = false, where, onOpen }: { line: Progress; labels?: boolean; where?: string; onOpen?: () => void }) {
  useColorScheme()
  return (
    <Pressable
      onPress={onOpen}
      disabled={!onOpen}
      accessibilityRole={onOpen ? 'button' : 'text'}
      accessibilityLabel={lineLabel(line)}
      accessibilityHint={onOpen && (line.run ? 'Opens the run' : 'Opens the session')}
      style={({ pressed }) => [styles.line, pressed && styles.pressed]}
    >
      <View style={styles.head}>
        <View style={[styles.dot, { backgroundColor: standingColor(line.state) }]} />
        <Text style={styles.title} numberOfLines={1}>
          {lineTitle(line)}
        </Text>
        {where ? (
          <Text style={styles.where} numberOfLines={1}>
            {where}
          </Text>
        ) : null}
        <Text style={[styles.now, { color: wordColor(line.state) }]} numberOfLines={1}>
          {line.now}
        </Text>
        {onOpen ? <ChevronRight size={14} color={colors.textMuted} strokeWidth={2} style={styles.chevron} /> : null}
      </View>
      <Stages stages={line.stages} standing={line.state} labels={labels} />
    </Pressable>
  )
}

export function ProgressStrip({ lines, opener }: { lines: Progress[]; opener: Opener }) {
  useColorScheme()
  const [all, setAll] = useState(false)
  if (!lines.length) return null
  const { lines: shown, toggle } = strip(lines, all)
  return (
    <View style={styles.strip}>
      <ScrollView style={styles.scroll} keyboardShouldPersistTaps="handled" showsVerticalScrollIndicator={false}>
        {shown.map((line) => (
          <ProgressLine key={lineKey(line)} line={line} where={apart(lines, line)} onOpen={opener(line)} />
        ))}
      </ScrollView>
      {toggle ? (
        <Pressable onPress={() => setAll(!all)} accessibilityRole="button" accessibilityState={{ expanded: all }} hitSlop={spacing.sm} style={styles.toggle}>
          <Text style={styles.toggleText}>{toggle}</Text>
        </Pressable>
      ) : null}
    </View>
  )
}

export function StartedLines({ lines, opener }: { lines: Progress[]; opener: Opener }) {
  useColorScheme()
  if (!lines.length) return null
  return (
    <View style={styles.started}>
      {lines.map((line) => (
        <ProgressLine key={lineKey(line)} line={line} labels onOpen={opener(line)} />
      ))}
    </View>
  )
}

export function EarlierUpdates({ updates }: { updates?: SessionEvent[] }) {
  useColorScheme()
  if (!updates?.length) return null
  return (
    <Fold summary={`${updates.length} earlier ${updates.length === 1 ? 'update' : 'updates'}`}>
      <View style={styles.earlier}>
        {updates.map((update, at) => {
          const { when, text } = earlierLine(update)
          return (
            <View key={at}>
              <Text style={styles.earlierWhen}>{when}</Text>
              {text ? (
                <Text style={styles.earlierText} numberOfLines={3}>
                  {text}
                </Text>
              ) : null}
            </View>
          )
        })}
      </View>
    </Fold>
  )
}

const styles = themedStyleSheet(() => ({
  bar: { flexDirection: 'row', gap: spacing.xs },
  stage: { flex: 1, minWidth: 0, gap: spacing.xs },
  mark: { height: 4, borderRadius: 2 },
  name: { fontSize: 11, lineHeight: 14, color: colors.textMuted },
  nameNow: { fontWeight: '600', color: colors.textPrimary },
  nameFailed: { color: colors.statusRed },
  strip: { paddingHorizontal: spacing.lg, paddingTop: spacing.xs, borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: colors.borderSubtle },
  scroll: { flexGrow: 0, maxHeight: 220 },
  line: { minHeight: 44, justifyContent: 'center', gap: 6 },
  head: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm },
  dot: { width: 6, height: 6, borderRadius: 3 },
  title: { flexShrink: 1, fontSize: 13, fontWeight: '600', color: colors.textPrimary },
  where: { flexShrink: 0, maxWidth: '40%', fontSize: 12, color: colors.textMuted },
  now: { flexShrink: 0, maxWidth: '55%', marginLeft: 'auto', fontSize: 12 },
  chevron: { flexShrink: 0 },
  pressed: { opacity: feedback.pressedOpacity },
  toggle: { alignSelf: 'flex-start', minHeight: 28, justifyContent: 'center' },
  toggleText: { fontSize: 12, color: colors.textMuted },
  started: {
    marginTop: spacing.sm,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.xs,
    borderRadius: radii.floating,
    borderWidth: 1,
    borderColor: colors.floatingCardBorder,
    backgroundColor: colors.composerSurface
  },
  earlier: { gap: spacing.sm, paddingTop: spacing.xs, paddingLeft: 20 },
  earlierWhen: { fontSize: 12, lineHeight: 17, color: colors.textMuted },
  earlierText: { fontSize: 13, lineHeight: 18, color: colors.textSecondary }
}))
