import { SlidersHorizontalIcon, TriangleAlertIcon } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { GLASS } from '@/components/viewer/toolbar-button'
import type { EditState } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

import { PEEK_KEY, type usePeek } from './use-peek'

const BADGE = `${GLASS} h-10 min-w-0 rounded-full px-3 text-xs font-semibold`

/** Says that a photo is edited, or why it does not show its edit; it switches to the original, or shows it while held. */
export function EditBadge({
  state,
  button,
}: {
  /** That of an edit made here; an edited photo may also have arrived as one. */
  state: EditState | undefined
  button: ReturnType<typeof usePeek>['button']
}) {
  if (state && state !== 'ready') {
    const [Icon, text] =
      state === 'pending' ? [Spinner, m.viewer_edit_pending()] : [TriangleAlertIcon, m.viewer_edit_failed()]
    return (
      <p role="status" className={`${BADGE} flex items-center gap-1.5`}>
        <Icon aria-hidden className="size-4 shrink-0" />
        <span className="truncate">{text}</span>
      </p>
    )
  }
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            variant="ghost"
            aria-label={`${m.viewer_edited()}: ${m.edit_compare()}`}
            className={`${BADGE} touch-none aria-pressed:bg-primary aria-pressed:text-primary-foreground`}
            {...button}
          />
        }
      >
        <SlidersHorizontalIcon aria-hidden />
        {m.viewer_edited()}
      </TooltipTrigger>
      <TooltipContent>{m.peek_hint({ label: m.edit_compare(), key: PEEK_KEY })}</TooltipContent>
    </Tooltip>
  )
}
