import { useState } from 'react'
import { StyleSheet, Text } from 'react-native'
import { MessageSquare, Send, Square, SquareTerminal } from 'lucide-react-native'
import type { ActionEvent, PullEvent } from '../types'
import { ConfirmModal } from '../../ui/ConfirmModal'
import { PageField } from '../../ui/PageField'
import { colors, spacing, themedStyleSheet, useColorScheme } from '../../ui/theme'
import { goesOn, pullKind, pullTitle, repairNote, sendable, sentNote, stuckLine } from './model'
import { Buttons, CardButton, CardFrame, CardHead, MonoBox, NoteLine } from './parts'

export type StuckCardProps = {
  event: PullEvent
  step?: ActionEvent | null
  onSend: (text: string) => Promise<void>
  onStop: () => Promise<void>
  onOpen: (machine: string, name: string) => void
}

export function StuckCard({ event, step, onSend, onStop, onOpen }: StuckCardProps) {
  useColorScheme()
  const [message, setMessage] = useState<string | null>(null)
  const [busy, setBusy] = useState<'send' | 'stop' | null>(null)
  const [asking, setAsking] = useState(false)
  const [stopped, setStopped] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const badge = pullKind(event)
  const sent = sentNote(event, step, busy === 'send')
  const note = repairNote(event)
  const there = goesOn(event) && !stopped
  const canSend = there && sendable(event, sent)
  const writing = canSend && message !== null

  async function run(what: 'send' | 'stop', call: () => Promise<void>) {
    setBusy(what)
    setError(null)
    try {
      await call()
      setMessage(null)
      if (what === 'stop') setStopped(true)
    } catch (caught) {
      setError(caught instanceof Error && caught.message ? caught.message : 'It did not work. Try again.')
    } finally {
      setBusy(null)
    }
  }

  return (
    <CardFrame accent={there ? badge.tone : undefined}>
      <CardHead
        icon={SquareTerminal}
        tint={there ? badge.tone : undefined}
        title={pullTitle(event).text}
        where={`${event.name} on ${event.machine}${event.branch ? ` · ${event.branch}` : ''}`}
        badge={badge}
      />
      <Text style={styles.line}>{stuckLine(event)}</Text>
      {event.screen ? <MonoBox text={event.screen} /> : null}
      {note ? <NoteLine text={note.text} tone={note.tone} /> : null}
      {stopped ? <NoteLine text="You stopped it." /> : null}
      {error ? <NoteLine text={error} tone="error" /> : null}
      {sent?.text ? <NoteLine text={sent.text} tone={sent.tone} /> : null}
      {writing ? (
        <>
          <PageField value={message ?? ''} onChangeText={setMessage} multiline autoFocus accessibilityLabel={`Message to ${event.name}`} style={styles.field} />
          <Buttons>
            <CardButton label="Send" icon={Send} primary disabled={!message?.trim()} onPress={() => void run('send', () => onSend((message ?? '').trim()))} />
            <CardButton label="Cancel" onPress={() => setMessage(null)} />
          </Buttons>
        </>
      ) : (
        <Buttons>
          {canSend ? <CardButton label="Send a message" icon={MessageSquare} primary disabled={busy !== null} onPress={() => setMessage(event.instruction ?? '')} /> : null}
          <CardButton label="Open" icon={SquareTerminal} onPress={() => onOpen(event.machine, event.name)} />
          {there ? <CardButton label="Stop" icon={Square} busy={busy === 'stop'} disabled={busy !== null} onPress={() => setAsking(true)} /> : null}
        </Buttons>
      )}
      <ConfirmModal
        visible={asking}
        title="Stop this session?"
        message={`${event.name} on ${event.machine} will be stopped.`}
        confirmLabel="Stop"
        destructive
        onConfirm={() => void run('stop', onStop)}
        onCancel={() => setAsking(false)}
      />
    </CardFrame>
  )
}

const styles = themedStyleSheet(() => ({
  line: { fontSize: 14, lineHeight: 20, color: colors.textSecondary },
  field: {
    minHeight: 88,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.sm,
    borderWidth: StyleSheet.hairlineWidth,
    borderColor: colors.borderSubtle,
    textAlignVertical: 'top'
  }
}))
