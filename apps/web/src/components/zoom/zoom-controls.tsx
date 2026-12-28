import { MinusIcon, PlusIcon } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { ToolbarButton } from '@/components/viewer/toolbar-button'
import { STEP } from '@/lib/zoom'
import { m } from '@/paraglide/messages'

/** The zoom of photos compared with each other: `scale` times as large as fitting, `actual` times is every pixel. */
export function ZoomControls({
  scale,
  actual,
  onZoom,
  onReset,
  resetKey,
}: {
  scale: number
  actual: number
  onZoom: (factor: number) => void
  onReset: () => void
  /** The key that resets as well, where there is one. */
  resetKey?: string
}) {
  return (
    <div className="flex items-center max-sm:hidden" role="group" aria-label={m.zoom_controls()}>
      <ToolbarButton label={m.zoom_out()} shortcut="-" disabled={scale <= 1} onClick={() => onZoom(1 / STEP)}>
        <MinusIcon />
      </ToolbarButton>
      <Button
        variant="ghost"
        size="sm"
        aria-label={m.zoom_reset()}
        aria-keyshortcuts={resetKey}
        onClick={onReset}
        className="min-w-16 tabular-nums"
      >
        {scale <= 1 ? m.zoom_fit() : `${Math.round((scale / actual) * 100)} %`}
      </Button>
      <ToolbarButton label={m.zoom_in()} shortcut="+" onClick={() => onZoom(STEP)}>
        <PlusIcon />
      </ToolbarButton>
    </div>
  )
}
