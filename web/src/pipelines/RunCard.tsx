import { AlertCircle } from 'lucide-react'
import { PullBadge, RiskChip } from '@/dashboard/PullMarks'
import { DeployLine } from '@/deploysteps/DeploySteps'
import { deployLine } from '@/deploysteps/model'
import { FollowUps } from '@/followups/FollowUps'
import { cn } from '@/lib/class-names'
import { Inline } from '@/lib/markdown'
import { cardItems, type Card, type CardItem } from './model'

function Part({ id, title, children, className }: { id: string; title: string; children: React.ReactNode; className?: string }) {
  return (
    <section data-part={id} className={cn('grid gap-1', className)}>
      <h5 className="text-[11px] font-semibold text-muted-foreground">{title}</h5>
      {children}
    </section>
  )
}

function Lines({ items, named, listed }: { items: CardItem[]; named: boolean; listed?: boolean }) {
  const line = (item: CardItem) => (
    <>
      <span className="[overflow-wrap:anywhere] whitespace-pre-line">
        <Inline text={item.text} />
      </span>
      {named && item.step && <span className="text-xs whitespace-nowrap text-muted-foreground"> · {item.step}</span>}
    </>
  )
  if (items.length === 1 && !listed) return <p>{line(items[0])}</p>
  return (
    <ul className="grid list-disc gap-1 pl-4">
      {items.map((item, i) => (
        <li key={i}>{line(item)}</li>
      ))}
    </ul>
  )
}

function YourPart({ card, named }: { card: Card; named: boolean }) {
  if (card.check.length) return <Lines items={card.check} named={named} listed />
  if (card.says_check) return <p className="text-muted-foreground">Nothing to check.</p>
  return (
    <p className="flex items-center gap-1.5 text-status-warning-text">
      <AlertCircle className="size-3.5 shrink-0" /> The report does not say what to check.
    </p>
  )
}

const SAID = [
  ['changes', 'What changes'],
  ['tested', 'Tested'],
  ['left', 'Not done'],
  ['noticed', 'Follow-ups']
] as const

export function RunCard({ card, reload }: { card: Card; reload?: () => Promise<unknown> }) {
  const steps = new Set(cardItems(card).map((i) => i.step))
  const named = steps.size > 1
  const p = card.pull
  const risks = p?.state === 'open' && p.risk?.level !== 'low' ? p.risk?.reasons || [] : []
  return (
    <div id="pl-card" className="grid gap-3 text-[13px] leading-relaxed">
      {(card.open || card.check.length > 0) && (
        <Part id="check" title="Your part">
          <YourPart card={card} named={named} />
        </Part>
      )}
      {SAID.map(([id, title]) => {
        const items = card[id] || []
        return items.length ? (
          <Part key={id} id={id} title={title}>
            <Lines items={items} named={named} />
          </Part>
        ) : null
      })}
      {card.followups && reload && (
        <Part id="followups" title="Follow-ups" className={card.open ? 'border-b border-border pb-3' : undefined}>
          <FollowUps group={card.followups} reload={reload} />
        </Part>
      )}
      {card.deploy_steps && <DeployLine list={card.deploy_steps.list} text={deployLine(card.deploy_steps)} />}
      {p && (
        <Part id="pull" title={p.forge === 'gitlab' ? 'Merge request' : 'Pull request'}>
          <div className="flex flex-wrap items-center gap-1.5">
            <PullBadge p={p} />
            <RiskChip p={p} />
          </div>
          {risks.length > 0 && <p className="text-xs text-muted-foreground">{risks.join('. ')}</p>}
        </Part>
      )}
    </div>
  )
}
