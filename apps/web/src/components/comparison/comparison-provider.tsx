import { useLocation } from '@tanstack/react-router'
import { type ReactNode, useCallback, useState } from 'react'

import { MediaUrlsContext } from '@/components/media-urls'

import { type Compared, ComparisonContext } from './comparison-context'
import { ComparisonView } from './comparison-view'

export function ComparisonProvider({ children }: { children: ReactNode }) {
  const page = useLocation({ select: ({ pathname }) => pathname })
  const [open, setOpen] = useState<Compared & { page: string }>()
  const start = useCallback((compared: Compared) => setOpen({ ...compared, page }), [page])
  const close = useCallback(() => setOpen(undefined), [])
  // Going back in the browser leaves it with its page.
  if (open && open.page !== page) setOpen(undefined)
  return (
    <ComparisonContext value={start}>
      {children}
      {open && (
        <MediaUrlsContext value={open.urls}>
          <ComparisonView entries={open.entries} onClose={close} />
        </MediaUrlsContext>
      )}
    </ComparisonContext>
  )
}
