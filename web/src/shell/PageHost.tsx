import { useEffect, useRef, useState } from 'react'
import { PAGES, type PageId } from './pages'

type Frames = Map<PageId, HTMLIFrameElement>

const RELEASE_HIDDEN_MS = 5 * 60_000

// A page loads once and stays alive behind the others, so switching back soon never reloads it.
// One left hidden for minutes is let go, since each frame holds a whole page in memory.
export function PageHost({
  page,
  pending,
  native,
  onFrames,
  children
}: {
  page: PageId
  pending: { id: PageId; search: string } | null
  native: PageId[]
  onFrames: (frames: Frames) => void
  children?: React.ReactNode
}) {
  const [visited, setVisited] = useState<Map<PageId, string>>(() => new Map([[page, '']]))
  const frames = useRef<Frames>(new Map())

  useEffect(() => {
    setVisited((v) => (v.has(page) ? v : new Map(v).set(page, '')))
  }, [page])

  useEffect(() => {
    const hidden = [...visited.keys()].filter((id) => id !== page && !native.includes(id))
    if (!hidden.length) return
    const release = setTimeout(
      () =>
        setVisited((v) => {
          const next = new Map(v)
          for (const id of hidden) next.delete(id)
          return next
        }),
      RELEASE_HIDDEN_MS
    )
    return () => clearTimeout(release)
  }, [page, visited, native])

  useEffect(() => {
    if (!pending) return
    setVisited((v) => (v.has(pending.id) ? v : new Map(v).set(pending.id, pending.search)))
  }, [pending])

  return (
    <div className="relative min-h-0 min-w-0 flex-1">
      {PAGES.filter((p) => visited.has(p.id) && !native.includes(p.id)).map((p) => {
        const search = visited.get(p.id) || ''
        const src = `${p.legacy}${search}`
        return (
          <iframe
            key={p.id}
            title={p.name}
            src={src}
            data-yardbell-host=""
            data-unzoom=""
            ref={(el) => {
              if (el) frames.current.set(p.id, el)
              else frames.current.delete(p.id)
              onFrames(frames.current)
            }}
            className="absolute inset-0 size-full border-0 bg-background"
            hidden={p.id !== page}
          />
        )
      })}
      {children}
    </div>
  )
}
