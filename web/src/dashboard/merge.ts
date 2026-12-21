import { confirmAction } from '@/lib/confirm'
import { api, enc, mergeText, type PullInfo } from './model'

export async function mergePull(s: { machine: string; tmux: string; pull: PullInfo }): Promise<boolean> {
  const text = mergeText(s.pull)
  if (!(await confirmAction({ title: text.title, body: text.body, confirm: 'Merge' }))) return false
  await api('POST', `/sessions/${enc(s.machine)}/${enc(s.tmux)}/merge`, { head: s.pull.head })
  return true
}
