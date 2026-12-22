import { createFileRoute, Outlet } from '@tanstack/react-router'
import { useState } from 'react'

import { RevealContext, type RevealRequest } from '@/components/timeline/reveal'
import { Timeline } from '@/components/timeline/timeline'
import { FileDropZone } from '@/components/upload/drop-zone'
import type { TimelineScope } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

export interface PhotosSearch {
  /** Absent for both libraries. */
  scope?: Exclude<TimelineScope, 'all'>
}

/** The timeline, which stays in place under the viewer so closing it returns to the same spot. */
export const Route = createFileRoute('/_app/_photos')({
  staticData: { title: m.nav_photos, uploads: true },
  validateSearch: (search: Record<string, unknown>): PhotosSearch =>
    search.scope === 'personal' || search.scope === 'shared' ? { scope: search.scope } : {},
  component: Photos,
})

function Photos() {
  const { scope } = Route.useSearch()
  const [reveal, setReveal] = useState<RevealRequest>()
  return (
    <RevealContext value={setReveal}>
      <Timeline scope={scope ?? 'all'} reveal={reveal} />
      <Outlet />
      <FileDropZone />
    </RevealContext>
  )
}
