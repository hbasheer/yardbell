import { GitMerge, GitPullRequest, GitPullRequestClosed, GitPullRequestDraft } from 'lucide-react'
import { cn } from '@/lib/class-names'
import { describe, pullStatus, ref, riskMark, type PullInfo } from './model'

export const TONE: Record<string, string> = {
  ok: 'border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300',
  bad: 'border-destructive/30 bg-destructive/10 text-destructive',
  warn: 'border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-300',
  pending: 'border-sky-500/30 bg-sky-500/10 text-sky-700 dark:text-sky-300',
  done: 'border-violet-500/30 bg-violet-500/10 text-violet-700 dark:text-violet-300',
  '': 'border-border bg-muted/60 text-muted-foreground'
}
export const pill = 'inline-flex h-[18px] shrink-0 items-center gap-1 rounded-full border px-1.5 text-[10.5px] leading-none whitespace-nowrap'

const PR_ICON: Record<string, typeof GitPullRequest> = { open: GitPullRequest, draft: GitPullRequestDraft, merged: GitMerge, closed: GitPullRequestClosed }

export function PullBadge({ p }: { p?: PullInfo | null }) {
  if (!p) return null
  const { word, tone: t } = pullStatus(p)
  const Icon = PR_ICON[p.draft && p.state === 'open' ? 'draft' : p.state] || GitPullRequest
  return (
    <a href={p.url} target="_blank" rel="noopener" title={describe(p)} onClick={(e) => e.stopPropagation()} className={cn(pill, TONE[t], 'hover:underline')}>
      <Icon className="size-2.5" />
      <span className="tabular-nums">{ref(p)}</span>
      {word}
    </a>
  )
}

export function RiskChip({ p }: { p?: PullInfo | null }) {
  const risk = riskMark(p)
  if (!risk) return null
  return (
    <span title={risk.title} className={cn(pill, TONE[risk.tone])}>
      {risk.word}
    </span>
  )
}
