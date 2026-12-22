import { useRef, useState } from 'react'
import { api } from '@/pipelines/model'
import type { Months } from './model'

export function useLogMonths() {
  const [months, setMonths] = useState<Months | null>(null)
  const [error, setError] = useState('')
  const asked = useRef(0)
  const read = () => {
    const n = ++asked.current
    setMonths(null)
    setError('')
    api<Months>('GET', '/api/activity/months').then(
      (got) => n === asked.current && setMonths(got),
      (e: Error) => n === asked.current && setError(e.message)
    )
  }
  return { months, error, read }
}
