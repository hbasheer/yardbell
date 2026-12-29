import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useFocusEffect } from 'expo-router'
import { useCallback, useRef } from 'react'
import type { PairedServer } from '../../servers/store'
import { getDispatchAgents, getMemory, getServerSettings, getTriggers, type ServerSettings } from '../serverApi'
import { useGuardedTask } from '../../pipelines/queries'

export const serverSettingsKey = (serverId: string) => ['server-settings', serverId] as const
export const memoryKey = (serverId: string) => ['server-memory', serverId] as const
export const triggersKey = (serverId: string) => ['server-triggers', serverId] as const

export function serverSettingsQuery(server: PairedServer) {
  return {
    queryKey: serverSettingsKey(server.id),
    queryFn: () => getServerSettings(server),
    staleTime: 15_000,
    meta: { serverId: server.id }
  }
}

export function useServerSettings(server: PairedServer) {
  const query = useQuery(serverSettingsQuery(server))
  const refetch = useRef(query.refetch)
  refetch.current = query.refetch
  const focused = useRef(false)
  useFocusEffect(
    useCallback(() => {
      if (focused.current) void refetch.current()
      focused.current = true
    }, [])
  )
  return query
}

export function useMemory(server: PairedServer) {
  return useQuery({ queryKey: memoryKey(server.id), queryFn: () => getMemory(server), meta: { serverId: server.id } })
}

export function useDispatchAgents(server: PairedServer) {
  return useQuery({ queryKey: ['dispatch-agents', server.id], queryFn: () => getDispatchAgents(server), retry: false, meta: { serverId: server.id } })
}

export function useTriggers(server: PairedServer, poll: boolean) {
  return useQuery({
    queryKey: triggersKey(server.id),
    queryFn: () => getTriggers(server),
    refetchInterval: poll ? 8000 : false,
    meta: { serverId: server.id }
  })
}

export function mergeSettings(old: ServerSettings | undefined, next: Partial<ServerSettings>): ServerSettings {
  return { ...old, ...next }
}

export function useSettingsTask(server: PairedServer, extra: () => readonly (readonly unknown[])[] = () => []) {
  const queryClient = useQueryClient()
  const task = useGuardedTask(server.id, () => [serverSettingsKey(server.id), ...extra()] as never)
  const adopt = (next: Partial<ServerSettings>) => queryClient.setQueryData<ServerSettings>(serverSettingsKey(server.id), (old) => mergeSettings(old, next))
  return { ...task, adopt }
}
