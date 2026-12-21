import { useState } from 'react'
import { ConfirmModal } from '@/ui/ConfirmModal'
import { PageField } from '@/ui/PageField'
import { HAND_BODY, HAND_TITLE } from './model'

export function HandSheet({ name, visible, onHand, onClose }: { name: string; visible: boolean; onHand: (line: string) => void; onClose: () => void }) {
  const [line, setLine] = useState('')
  return (
    <ConfirmModal
      visible={visible}
      title={HAND_TITLE(name)}
      message={HAND_BODY}
      details={<PageField value={line} onChangeText={setLine} maxLength={500} accessibilityLabel="A line for the AI" multiline />}
      confirmLabel="Hand to the AI"
      onConfirm={() => {
        onHand(line.trim())
        setLine('')
      }}
      onCancel={onClose}
    />
  )
}
