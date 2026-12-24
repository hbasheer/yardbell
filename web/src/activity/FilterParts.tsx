import { useEffect, useRef, useState } from 'react'
import { Check, ChevronDown, Search } from 'lucide-react'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { cn } from '@/lib/class-names'

export const pillClass = (on: boolean) =>
  cn(
    'inline-flex h-7 items-center gap-1 rounded-full border px-2.5 text-xs transition-colors outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50',
    on ? 'border-foreground/25 bg-accent text-foreground' : 'border-border text-muted-foreground hover:text-foreground'
  )

export function Choose({ label, any, value, choices, onPick }: { label: string; any: string; value: string; choices: [string, string][]; onPick: (value: string) => void }) {
  const current = choices.find(([v]) => v === value)?.[1] || value
  return (
    <DropdownMenu>
      <DropdownMenuTrigger aria-label={`${label}: ${value ? current : any}`} className={pillClass(Boolean(value))}>
        {value ? current : any}
        <ChevronDown aria-hidden className="size-3 opacity-70" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="max-h-80 max-w-xs overflow-y-auto">
        {[['', any], ...choices].map(([v, name]) => (
          <DropdownMenuItem key={v} onSelect={() => onPick(v)}>
            <Check className={cn('size-3.5', v !== value && 'invisible')} />
            <span className="min-w-0 truncate">{name}</span>
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

export function SearchBox({ value, label, placeholder, onSearch }: { value: string; label: string; placeholder: string; onSearch: (value: string | null) => void }) {
  const [text, setText] = useState(value)
  const typed = useRef(0)
  useEffect(() => () => clearTimeout(typed.current), [])
  const search = (next: string) => {
    setText(next)
    clearTimeout(typed.current)
    typed.current = window.setTimeout(() => onSearch(next.trim() || null), 250)
  }
  return (
    <div className="relative w-56 max-w-full max-sm:w-full">
      <Search className="pointer-events-none absolute top-1/2 left-2 size-3.5 -translate-y-1/2 text-muted-foreground" />
      <input
        value={text}
        onChange={(e) => search(e.target.value)}
        placeholder={placeholder}
        aria-label={label}
        className="h-7 w-full rounded-md border border-input bg-muted/55 pr-2 pl-7 text-xs outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50"
      />
    </div>
  )
}
