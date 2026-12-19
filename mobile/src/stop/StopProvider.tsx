import { useQueryClient } from '@tanstack/react-query'
import { Server } from 'lucide-react-native'
import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from 'react'
import { routeIfSignedOut } from '../api/signedOut'
import { listServers, onServersChanged, type PairedServer } from '../servers/store'
import type { StateView } from '../state/types'
import { stateKey } from '../state/useServerState'
import { ActionSheet } from '../ui/ActionSheet'
import { ConfirmModal } from '../ui/ConfirmModal'
import { reachOf, resumeServer, stopBody, stopServer, stopTarget, stopTitle, type Doing, type Note } from './model'

type StopApi = {
  ask: (onScreen?: PairedServer) => void
  resume: (server: PairedServer) => void
  notes: Readonly<Record<string, Note>>
  moving: Readonly<Record<string, Doing>>
}

const StopContext = createContext<StopApi>({ ask: () => {}, resume: () => {}, notes: {}, moving: {} })

export function useStop(): StopApi {
  return useContext(StopContext)
}

export function StopProvider({ children }: { children: ReactNode }) {
  const queryClient = useQueryClient()
  const [servers, setServers] = useState<PairedServer[]>([])
  const [picking, setPicking] = useState(false)
  const [asked, setAsked] = useState<PairedServer | null>(null)
  const [confirming, setConfirming] = useState(false)
  const [notes, setNotes] = useState<Record<string, Note>>({})
  const [moving, setMoving] = useState<Record<string, Doing>>({})
  const [failure, setFailure] = useState<{ title: string; message: string } | null>(null)

  useEffect(() => {
    listServers()
      .then(setServers)
      .catch((error) => console.error('Could not read saved servers', error))
    return onServersChanged(setServers)
  }, [])

  const stateOf = (server: PairedServer) => queryClient.getQueryData<StateView>(stateKey(server.id))

  const ask = useCallback(
    (onScreen?: PairedServer) => {
      const server = stopTarget(servers, onScreen)
      if (!server) {
        setPicking(true)
        return
      }
      setAsked(server)
      setConfirming(true)
    },
    [servers]
  )

  const move = useCallback(
    async (server: PairedServer, doing: Doing) => {
      const readState = () => queryClient.refetchQueries({ queryKey: stateKey(server.id) }).catch(() => {})
      setMoving((all) => ({ ...all, [server.id]: doing }))
      try {
        if (doing === 'stopping') {
          const note = await stopServer(server)
          setNotes((all) => ({ ...all, [server.id]: note }))
        } else {
          await resumeServer(server)
        }
        await readState()
      } catch (error) {
        void readState()
        if (!routeIfSignedOut(error, server.id))
          setFailure({
            title: doing === 'stopping' ? `Could not stop everything on ${server.machine}` : `Could not resume ${server.machine}`,
            message: error instanceof Error ? error.message : String(error)
          })
      }
      setMoving(({ [server.id]: _, ...others }) => others)
    },
    [queryClient]
  )

  const resume = useCallback((server: PairedServer) => void move(server, 'resuming'), [move])
  const api = useMemo(() => ({ ask, resume, notes, moving }), [ask, resume, notes, moving])

  return (
    <StopContext value={api}>
      {children}
      <ActionSheet
        visible={picking}
        title="Stop all agents on which server?"
        actions={servers.map((server) => ({
          id: server.id,
          label: server.machine,
          icon: Server,
          hint: reachOf(server, stateOf(server)),
          status: stateOf(server)?.stop ? 'Stopped' : undefined,
          closeBeforePress: true,
          onPress: () => ask(server)
        }))}
        onClose={() => setPicking(false)}
      />
      <ConfirmModal
        visible={confirming}
        title={asked ? stopTitle(asked) : ''}
        message={asked ? stopBody(asked, stateOf(asked)) : undefined}
        confirmLabel="Stop everything"
        destructive
        onConfirm={() => asked && void move(asked, 'stopping')}
        onCancel={() => setConfirming(false)}
      />
      <ConfirmModal
        visible={failure !== null}
        title={failure?.title ?? ''}
        message={failure?.message}
        cancelLabel={null}
        confirmLabel="OK"
        onCancel={() => setFailure(null)}
      />
    </StopContext>
  )
}
