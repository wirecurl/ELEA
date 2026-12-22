import { Outlet } from '@tanstack/react-router'
import { type ReactNode, useState } from 'react'

import type { TimelineScope, TimelineView } from '@/lib/api/schema.gen'

import { RevealContext, type RevealRequest } from './reveal'
import { Timeline } from './timeline'

/** A timeline view, which stays in place under the viewer so closing it returns to the same spot. */
export function TimelinePage({
  view,
  scope,
  children,
}: {
  view: TimelineView
  scope: TimelineScope
  children?: ReactNode
}) {
  const [reveal, setReveal] = useState<RevealRequest>()
  return (
    <RevealContext value={setReveal}>
      <Timeline view={view} scope={scope} reveal={reveal} />
      <Outlet />
      {children}
    </RevealContext>
  )
}
