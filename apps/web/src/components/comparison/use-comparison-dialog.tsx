import { useLocation } from '@tanstack/react-router'
import { type ReactNode, useCallback, useState } from 'react'

import { MediaUrlsContext } from '@/components/media-urls'

import type { Compared } from './comparison-context'
import { ComparisonView } from './comparison-view'

/** `show` opens a comparison, and `dialog`, where it is rendered, holds it. It closes with its page. */
export function useComparisonDialog(): { show: (compared: Compared) => void; dialog: ReactNode } {
  const page = useLocation({ select: ({ pathname }) => pathname })
  const [open, setOpen] = useState<Compared & { page: string }>()
  const show = useCallback((compared: Compared) => setOpen({ ...compared, page }), [page])
  const close = useCallback(() => setOpen(undefined), [])
  // Going back in the browser leaves it with its page.
  if (open && open.page !== page) setOpen(undefined)
  return {
    show,
    dialog: open && (
      <MediaUrlsContext value={open.urls}>
        <ComparisonView entries={open.entries} from={open.from} onTrashed={open.onTrashed} onClose={close} />
      </MediaUrlsContext>
    ),
  }
}
