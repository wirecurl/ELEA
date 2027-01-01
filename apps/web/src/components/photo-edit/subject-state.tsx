import { CircleAlertIcon, XIcon } from 'lucide-react'
import { type ReactNode, useEffectEvent, useLayoutEffect, useRef } from 'react'

import { IconButton } from '@/components/icon-button'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import type { SubjectKind } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

import type { SubjectTool } from './use-subject'

const SEARCHING: Record<SubjectKind, () => string> = {
  subject: m.edit_subject_searching,
  sky: m.edit_sky_searching,
  person: m.edit_persons_searching,
}
const CANCEL: Record<SubjectKind, () => string> = {
  subject: m.edit_subject_cancel,
  sky: m.edit_sky_cancel,
  person: m.edit_persons_cancel,
}

/**
 * That something is looked for in the photo, or why there is none. `onGone` hears when a button goes that has the focus.
 */
export function SubjectState({ tool, onGone }: { tool: SubjectTool; onGone: () => void }) {
  const { search, notice, added } = tool
  return (
    <div aria-live="polite">
      {added && <p className="sr-only">{added}</p>}
      {search && (
        <Row key="search" onGone={onGone}>
          <Spinner aria-hidden className="mt-0.5 text-muted-foreground" />
          <p className="min-w-0 flex-1 text-pretty">
            {SEARCHING[search.kind]()} <span className="text-muted-foreground">{m.edit_subject_searching_about()}</span>
          </p>
          <Button variant="outline" size="sm" aria-label={CANCEL[search.kind]()} onClick={tool.drop}>
            {m.ui_cancel()}
          </Button>
        </Row>
      )}
      {notice && (
        <Row key="notice" onGone={onGone}>
          <CircleAlertIcon className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
          <div className="flex min-w-0 flex-1 flex-col items-start gap-2">
            <p className="text-pretty">{notice.words}</p>
            {notice.again && (
              <Button variant="outline" size="sm" onClick={() => notice.again && tool.add(notice.again)}>
                {m.error_retry()}
              </Button>
            )}
          </div>
          <IconButton size="icon-sm" label={m.ui_close()} className="-my-1.5" onClick={tool.hush}>
            <XIcon />
          </IconButton>
        </Row>
      )}
    </div>
  )
}

/** What takes the place of a list entry for a while. */
export function Row({ onGone, children }: { onGone: () => void; children: ReactNode }) {
  const row = useRef<HTMLDivElement>(null)
  const tell = useEffectEvent(onGone)
  useLayoutEffect(() => {
    const element = row.current
    return () => {
      if (element?.contains(document.activeElement)) tell()
    }
  }, [])
  return (
    <div ref={row} className="flex items-start gap-3 rounded-xl bg-muted p-3 text-sm">
      {children}
    </div>
  )
}
