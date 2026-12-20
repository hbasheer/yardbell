import { Button } from '@/components/ui/button'
import { cn } from '@/lib/class-names'
import type { SettingsData } from './Integrations'
import { Group, inputClass, Row, SwitchRow } from './ui'

const MOMENTS = [
  ['started', 'Work started', 'A run begins to write code, or a session opens a draft pull request.'],
  ['review', 'Pull request ready for review', 'It is not a draft, or not any more.'],
  ['merged', 'Merged', 'When no other pull request of the ticket is open.']
] as const

export type LinearSettings = {
  team: { id: string; name: string } | null
  move_tickets: boolean
  names: Record<(typeof MOMENTS)[number][0], string>
  missing: { team: string; state: string }[]
  problem: string
}

function Trouble({ missing, problem }: LinearSettings) {
  const told = missing.map((m) => `${m.team} has no state named ${m.state}, so its tickets stay where they are.`)
  if (problem) told.push(`The last try did not work: ${problem}`)
  return told.map((text) => (
    <span key={text} role="status" className="mt-1 block text-amber-700 dark:text-amber-300">
      {text}
    </span>
  ))
}

export function LinearTickets({ data, save }: { data: SettingsData; save: (change: object) => void }) {
  const { team, move_tickets, names } = data.linear
  return (
    <Group title="Linear tickets" description="What Yardbell writes in Linear, beside the steps of your pipelines.">
      <SwitchRow
        label="Move Linear tickets by itself"
        description={
          <>
            Yardbell moves a ticket to the next state as the work on it goes on, and your team sees that. Only forward, only tickets that are assigned to you or that a run works on, and never one that is done or that someone else moved.
            {move_tickets && ' Leave a name empty to do nothing then.'}
            <Trouble {...data.linear} />
          </>
        }
        checked={move_tickets}
        onChange={(on) => save({ move_tickets: on })}
      />
      {move_tickets &&
        MOMENTS.map(([name, label, when]) => (
          <Row
            key={name}
            label={label}
            description={when}
            control={
              <input
                key={names[name]}
                defaultValue={names[name]}
                onBlur={(e) => e.target.value.trim() !== names[name] && save({ [name]: e.target.value })}
                aria-label={`State for ${label}`}
                placeholder="Do nothing"
                maxLength={100}
                spellCheck={false}
                className={cn(inputClass, 'w-48')}
              />
            }
          />
        ))}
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
