import { ApiClient } from '../api/client'
import type { PairedServer } from '../servers/store'

const sessionPath = (machine: string, name: string) => `/sessions/${encodeURIComponent(machine)}/${encodeURIComponent(name)}`

export function takeOver(server: PairedServer, machine: string, name: string, fetchImpl?: typeof fetch) {
  return new ApiClient(server, fetchImpl).post<{ driver: string }>(`${sessionPath(machine, name)}/take-over`, {})
}

export function handToAi(server: PairedServer, machine: string, name: string, line: string, fetchImpl?: typeof fetch) {
  return new ApiClient(server, fetchImpl).post<{ driver: string }>(`${sessionPath(machine, name)}/hand-to-ai`, { line })
}

async function conversationAt(server: PairedServer, path: string, fetchImpl?: typeof fetch): Promise<string> {
  const found = await new ApiClient(server, fetchImpl).get<{ id: string }>(`${path}/conversation`)
  return found.id
}

export function aiConversationOf(server: PairedServer, machine: string, name: string, fetchImpl?: typeof fetch): Promise<string> {
  return conversationAt(server, `/api/ai${sessionPath(machine, name)}`, fetchImpl)
}

export function aiConversationOfRun(server: PairedServer, id: string, fetchImpl?: typeof fetch): Promise<string> {
  return conversationAt(server, `/api/ai/runs/${encodeURIComponent(id)}`, fetchImpl)
}

export function pauseAi(server: PairedServer, fetchImpl?: typeof fetch) {
  return new ApiClient(server, fetchImpl).post<{ since: string }>('/api/ai-pause', {})
}

export function resumeAi(server: PairedServer, fetchImpl?: typeof fetch) {
  return new ApiClient(server, fetchImpl).delete<{ resumed: boolean }>('/api/ai-pause')
}
