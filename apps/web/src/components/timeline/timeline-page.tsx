import { Outlet } from '@tanstack/react-router'
import { type ReactNode, useState } from 'react'

import type { TimelineOf } from '@/lib/timeline/views'

import { RevealContext, type RevealRequest } from './reveal'
import { Timeline } from './timeline'

/** A timeline, which stays in place under the viewer so closing it returns to the same spot. */
export function TimelinePage({ of, children }: { of: TimelineOf; children?: ReactNode }) {
  const [reveal, setReveal] = useState<RevealRequest>()
  return (
    <RevealContext value={setReveal}>
      <Timeline of={of} reveal={reveal} />
      <Outlet />
      {children}
    </RevealContext>
  )
}
