import { cn } from '@/lib/class-names'
import { markOf, type Driver } from '@/lib/mode'

const chip = 'inline-flex h-[16px] shrink-0 items-center rounded border px-1.5 text-[10px] leading-none font-medium'
const plain = 'border-foreground/20 bg-foreground/[0.06] text-foreground/70'

export function AiMark({ driver, line, title, className }: { driver?: Driver | null; line?: string; title?: string; className?: string }) {
  const mark = markOf(driver, line)
  if (!mark) return null
  return (
    <span
      title={title ?? mark.title}
      data-driver={driver}
      className={cn(chip, mark.word === 'AI' ? 'border-sky-500/40 bg-sky-500/10 text-sky-700 dark:text-sky-300' : plain, className)}
    >
      {mark.word}
    </span>
  )
}

export function HumanMark({ className }: { className?: string }) {
  return (
    <span title="You decide here. Nothing starts without you." data-mode="human" className={cn(chip, plain, className)}>
      Human
    </span>
  )
}
