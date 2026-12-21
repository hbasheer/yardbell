import { CirclePause } from 'lucide-react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { api } from '@/pipelines/model'
import type { Stop } from '@/lib/state'
import { since } from './EmergencyStop'

export async function pauseAi(): Promise<boolean> {
  try {
    await api('POST', '/api/ai-pause', {})
    return true
  } catch (e) {
    toast.error((e as Error).message)
    return false
  }
}

export async function resumeAi(): Promise<boolean> {
  try {
    await api('DELETE', '/api/ai-pause')
    return true
  } catch (e) {
    toast.error((e as Error).message)
    return false
  }
}

export function AiPauseBanner({ paused }: { paused: Stop | null | undefined }) {
  if (!paused) return null
  return (
    <div role="status" data-ai-pause-banner className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1 border-b border-amber-500/40 bg-amber-500/10 px-3 py-2 text-sm">
      <CirclePause className="size-4 shrink-0 text-amber-600 dark:text-amber-400" />
      <p className="min-w-0 flex-1">
        <strong>The AI is paused{since(paused.since)}.</strong> It decides nothing until you resume, and the sessions go on.
      </p>
      <Button size="sm" variant="outline" onClick={resumeAi}>
        Resume the AI
      </Button>
    </div>
  )
}
