import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/pipelines/model'
import { useYardbellState, type Mode } from '@/lib/state'
import { pauseAi, resumeAi } from '@/shell/AiPause'
import { Group, Row, Section, Segmented, SwitchRow } from './ui'

export function switchedText(name: string, mode: Mode, kept: number): string {
  if (mode === 'human') return `${name} is Human now.`
  if (kept === 0) return `${name} is AI now.`
  const them = kept === 1 ? 'The session running in it stays yours.' : `The ${kept} sessions running in it stay yours.`
  return `${name} is AI now. ${them}`
}

export function AgentModeSection() {
  const { state } = useYardbellState()
  const [chosen, setChosen] = useState<Record<string, Mode>>({})
  const projects = state?.projects || []

  async function choose(id: string, name: string, mode: Mode) {
    const before = chosen[id]
    setChosen((c) => ({ ...c, [id]: mode }))
    try {
      const res = await api<{ mode: Mode; kept: number }>('POST', '/api/projects/mode', { id, mode })
      toast(switchedText(name, res.mode, res.kept))
    } catch (e) {
      setChosen((c) => {
        const next = { ...c }
        if (before) next[id] = before
        else delete next[id]
        return next
      })
      toast.error((e as Error).message)
    }
  }

  return (
    <Section
      title="Agent mode"
      description="Human: you follow each session and decide, as now. AI: Yardbell's AI follows the work and makes a card for what it cannot decide. Only you merge, in both."
    >
      <p className="text-[12.5px] text-muted-foreground">The AI does not decide anything yet. For now the mode sets who each session belongs to.</p>
      <Group title="Projects">
        {projects.length === 0 ? (
          <Row label="No projects yet." description="Add a project in the sidebar. A session outside a project is always yours." />
        ) : (
          projects.map((p) => (
            <Row
              key={p.id}
              label={p.name}
              description={`${p.machine} · ${p.path}`}
              control={
                <Segmented<Mode>
                  label={`Agent mode for ${p.name}`}
                  value={chosen[p.id] || p.mode || 'human'}
                  onChange={(m) => choose(p.id, p.name, m)}
                  options={[
                    ['human', 'Human'],
                    ['ai', 'AI']
                  ]}
                />
              }
            />
          ))
        )}
      </Group>
      <Group>
        <SwitchRow
          label="Pause the AI"
          description="It decides nothing until you resume. The sessions go on."
          checked={Boolean(state?.ai?.paused)}
          onChange={(on) => void (on ? pauseAi() : resumeAi())}
        />
      </Group>
    </Section>
  )
}
