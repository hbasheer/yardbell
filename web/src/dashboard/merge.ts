import { askChoice, confirmAction } from '@/lib/confirm'
import { api, enc, mergeText, type PullInfo } from './model'

export type Risky = { level: string; reasons: string[] }

export function sureText(risk: Risky) {
  const named = [...new Set(risk.reasons.map((r) => r.split(': ')[0]))].join(', ')
  const what = risk.level === 'unknown' ? 'Its risk is not known' : `This is ${risk.level} risk`
  return `${what}${named ? `: ${named}` : ''}. Merge it anyway?`
}

const riskOf = (e: unknown): Risky | undefined => (e as { reply?: { risk?: Risky } })?.reply?.risk

// The server asks once more when nobody approved it and it is not low risk: the second tap is sure.
export async function mergePull(s: { machine: string; tmux: string; pull: PullInfo; number?: number; asked?: boolean }): Promise<boolean> {
  if (!s.asked) {
    const text = mergeText(s.pull)
    if (!(await confirmAction({ title: text.title, body: text.body, confirm: 'Merge' }))) return false
  }
  const url = `/sessions/${enc(s.machine)}/${enc(s.tmux)}/merge`
  const body = { head: s.pull.head, ...(s.number ? { number: s.number } : {}) }
  try {
    await api('POST', url, body)
    return true
  } catch (e) {
    const risk = riskOf(e)
    if (!risk) throw e
    const pick = await askChoice({
      title: sureText(risk),
      choices: [
        { value: 'cancel', label: 'Cancel' },
        { value: 'merge', label: 'Merge it', danger: true }
      ]
    })
    if (pick !== 'merge') return false
    await api('POST', url, { ...body, sure: true })
    return true
  }
}
