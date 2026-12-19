import { Button } from '@/components/ui/button'
import type { SettingsData } from './Integrations'
import { Group, Row } from './ui'

export type LinearSettings = { team: { id: string; name: string } | null }

export function LinearTickets({ data, save }: { data: SettingsData; save: (change: object) => void }) {
  const { team } = data.linear
  return (
    <Group title="Linear tickets" description="What Yardbell writes in Linear, beside the steps of your pipelines.">
      <Row
        label="Team for new tickets"
        description={
          team
            ? `A follow-up goes to the team of the ticket its work is for. Without one it goes to ${team.name}.`
            : 'A follow-up goes to the team of the ticket its work is for. Without one, Yardbell asks you once and remembers the team.'
        }
        control={
          team && (
            <Button size="sm" variant="outline" onClick={() => save({ forget_team: true })}>
              Ask me again
            </Button>
          )
        }
      />
    </Group>
  )
}
