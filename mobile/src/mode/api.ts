import { ApiClient } from '../api/client'
import type { PairedServer } from '../servers/store'

const sessionPath = (machine: string, name: string) => `/sessions/${encodeURIComponent(machine)}/${encodeURIComponent(name)}`

export function takeOver(server: PairedServer, machine: string, name: string, fetchImpl?: typeof fetch) {
  return new ApiClient(server, fetchImpl).post<{ driver: string }>(`${sessionPath(machine, name)}/take-over`, {})
}

export function handToAi(server: PairedServer, machine: string, name: string, line: string, fetchImpl?: typeof fetch) {
  return new ApiClient(server, fetchImpl).post<{ driver: string }>(`${sessionPath(machine, name)}/hand-to-ai`, { line })
}

export async function aiConversationOf(server: PairedServer, machine: string, name: string, fetchImpl?: typeof fetch): Promise<string> {
  const found = await new ApiClient(server, fetchImpl).get<{ id: string }>(`/api/ai${sessionPath(machine, name)}/conversation`)
  return found.id
}

export function pauseAi(server: PairedServer, fetchImpl?: typeof fetch) {
  return new ApiClient(server, fetchImpl).post<{ since: string }>('/api/ai-pause', {})
}

export function resumeAi(server: PairedServer, fetchImpl?: typeof fetch) {
  return new ApiClient(server, fetchImpl).delete<{ resumed: boolean }>('/api/ai-pause')
}
