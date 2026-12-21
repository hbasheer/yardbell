import { useQueryClient } from '@tanstack/react-query'
import { CirclePause } from 'lucide-react-native'
import { Alert } from 'react-native'
import { HeaderIconButton } from '@/home/HomeHeader'
import type { ServerState } from '@/state/views'
import { stateKey } from '@/state/useServerState'
import { pauseAi } from './api'
import { toPause } from './model'

export function PauseAiButton({ servers }: { servers: ServerState[] }) {
  const queryClient = useQueryClient()
  const held = toPause(servers)
  if (!held.length) return null
  const press = async () => {
    for (const { server } of held) {
      try {
        await pauseAi(server)
      } catch (error) {
        Alert.alert(`Could not pause the AI on ${server.machine}`, error instanceof Error ? error.message : String(error))
      }
      queryClient.refetchQueries({ queryKey: stateKey(server.id) }).catch(() => {})
    }
  }
  return <HeaderIconButton icon={CirclePause} label="Pause the AI" onPress={() => void press()} />
}
