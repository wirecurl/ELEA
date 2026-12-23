import { SlidersHorizontalIcon, TriangleAlertIcon } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { GLASS } from '@/components/viewer/toolbar-button'
import type { AssetEdit } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

import { useHold } from './use-hold'

const BADGE = `${GLASS} h-10 min-w-0 rounded-full px-3 text-xs font-semibold`

/** Says that a photo is edited, or why it does not show its edit; held, it shows the photo without it. */
export function EditBadge({
  edit,
  comparing,
  onCompare,
}: {
  edit: AssetEdit
  comparing: boolean
  onCompare: (comparing: boolean) => void
}) {
  const hold = useHold(comparing, onCompare)
  if (edit.state !== 'ready') {
    const [Icon, text] =
      edit.state === 'pending' ? [Spinner, m.viewer_edit_pending()] : [TriangleAlertIcon, m.viewer_edit_failed()]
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
            className={`${BADGE} touch-none`}
            {...hold}
          />
        }
      >
        <SlidersHorizontalIcon aria-hidden />
        {m.viewer_edited()}
      </TooltipTrigger>
      <TooltipContent>{m.edit_compare()}</TooltipContent>
    </Tooltip>
  )
}
