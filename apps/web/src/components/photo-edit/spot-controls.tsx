import { BandageIcon, EyeIcon, StampIcon, Trash2Icon } from 'lucide-react'

import { IconButton } from '@/components/icon-button'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { NEW_SPOT_SIZE, SPOT_SIZES } from '@/lib/retouch/shape'
import { m } from '@/paraglide/messages'

import { AmountSlider } from './amount-slider'
import { EDITOR_KEYS } from './editor-shortcuts'
import type { SpotNotice, Spots } from './use-spots'

const NOTICES: Record<SpotNotice, () => string> = {
  poor: m.edit_spot_poor,
  none: m.edit_spot_none,
  full: m.edit_spot_full,
}

/** How the chosen spot covers what is under it, and the next ones. */
export function SpotControls({ tool, disabled, onRemove }: { tool: Spots; disabled: boolean; onRemove: () => void }) {
  const { shown, notice, shows } = tool
  return (
    <div className="flex flex-col gap-3">
      {/* As high for every text, so that the photo stays where it is. */}
      <p role="status" className="min-h-10 text-sm text-pretty text-muted-foreground">
        {notice ? NOTICES[notice]() : m.edit_spot_about()}
      </p>
      <div className="flex min-h-9 flex-wrap items-center gap-1">
        <ToggleGroup
          aria-label={m.edit_spot_switch()}
          variant="outline"
          size="sm"
          spacing={0}
          disabled={disabled}
          value={[shown.copies ? 'copy' : 'heal']}
          onValueChange={([value]) => value && tool.setCopies(value === 'copy')}
          className="mr-auto"
        >
          <ToggleGroupItem value="heal">
            <BandageIcon data-icon="inline-start" />
            {m.edit_spot_heal()}
          </ToggleGroupItem>
          <ToggleGroupItem value="copy">
            <StampIcon data-icon="inline-start" />
            {m.edit_spot_copy()}
          </ToggleGroupItem>
        </ToggleGroup>
        {tool.chosen >= 0 && (
          <IconButton label={m.edit_spot_delete()} shortcut={EDITOR_KEYS.removeSpot} onClick={onRemove}>
            <Trash2Icon />
          </IconButton>
        )}
        {tool.spots.length > 0 && (
          <IconButton
            label={m.edit_spot_show()}
            aria-pressed={shows}
            className="aria-pressed:bg-muted"
            onClick={() => tool.setShows(!shows)}
          >
            <EyeIcon />
          </IconButton>
        )}
      </div>
      <AmountSlider
        label={m.edit_brush_size()}
        value={shown.size}
        neutral={NEW_SPOT_SIZE}
        min={SPOT_SIZES[0]}
        max={SPOT_SIZES[1]}
        disabled={disabled}
        onChange={tool.resize}
        onSettle={tool.settleSize}
      />
    </div>
  )
}
