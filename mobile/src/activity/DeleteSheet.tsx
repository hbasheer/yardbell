import { useRef } from 'react'
import { BottomDrawer } from '../ui/BottomDrawer'
import { ListGroup } from '../ui/ListGroup'
import { ListRow } from '../ui/ListRow'
import { SheetHeader } from '../ui/SheetHeader'
import { monthName } from './model'

type Props = { visible: boolean; before: string[]; onPick: (month: string) => void; onClose: () => void }

export function DeleteSheet({ visible, before, onPick, onClose }: Props) {
  const picked = useRef<string | null>(null)
  const pick = (month: string) => {
    picked.current = month
    onClose()
  }
  // The question is a modal too, and one cannot open while another is still closing.
  const closed = () => {
    const month = picked.current
    picked.current = null
    if (month) onPick(month)
  }
  return (
    <BottomDrawer visible={visible} onClose={onClose} onAfterClose={closed}>
      <SheetHeader title="Delete everything before" onClose={onClose} />
      <ListGroup>
        {before.map((month) => (
          <ListRow key={month} title={monthName(month)} onPress={() => pick(month)} />
        ))}
      </ListGroup>
    </BottomDrawer>
  )
}
