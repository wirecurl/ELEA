import { cn } from 'cn'
import { EyeIcon, Trash2Icon } from 'lucide-react'

import { IconButton } from '@/components/icon-button'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { NEW_SPOT_SIZE, SPOT_SIZES } from '@/lib/retouch/shape'
import { m } from '@/paraglide/messages'

import { AmountSlider } from './amount-slider'
import { EDITOR_KEYS } from './editor-shortcuts'
import type { EyeNotice, Eyes } from './use-eyes'
import type { SpotNotice, Spots } from './use-spots'

const SPOT_NOTICES: Record<SpotNotice, () => string> = {
  poor: m.edit_spot_poor,
  none: m.edit_spot_none,
  full: m.edit_spot_full,
}
const EYE_NOTICES: Record<EyeNotice, () => string> = {
  none: m.edit_eye_none,
  full: m.edit_eye_full,
}

/** What a tap on the photo does: cover a spot, in one of two ways, or darken a red eye. */
export function RetouchControls({
  spots,
  eyes,
  isOnEyes,
  disabled,
  onEyes,
  onRemove,
}: {
  spots: Spots
  /** Where the server knows of them. */
  eyes: Eyes | undefined
  isOnEyes: boolean
  disabled: boolean
  onEyes: (isOnEyes: boolean) => void
  /** Removes what is chosen. */
  onRemove: () => void
}) {
  const { shown } = spots
  const tool = eyes && isOnEyes ? eyes : spots
  const words =
    eyes && isOnEyes
      ? eyes.isLoading
        ? m.edit_eye_loading()
        : eyes.notice
          ? EYE_NOTICES[eyes.notice]()
          : m.edit_eye_about()
      : spots.notice
        ? SPOT_NOTICES[spots.notice]()
        : m.edit_spot_about()
  const count = isOnEyes ? eyes?.eyes.length : spots.spots.length
  return (
    <div className="flex flex-col gap-3">
      {/* As high for every text, so that the photo stays where it is. */}
      <p role="status" className="min-h-10 text-sm text-pretty text-muted-foreground">
        {words}
      </p>
      <div className="flex min-h-9 flex-wrap items-center gap-1">
        <ToggleGroup
          aria-label={m.edit_spot_switch()}
          variant="outline"
          size="sm"
          spacing={0}
          disabled={disabled}
          value={[isOnEyes ? 'eyes' : shown.copies ? 'copy' : 'heal']}
          onValueChange={([value]) => {
            if (!value) return
            onEyes(value === 'eyes')
            if (value === 'eyes') spots.leave()
            else spots.setCopies(value === 'copy')
          }}
          className="mr-auto"
        >
          <ToggleGroupItem value="heal">{m.edit_spot_heal()}</ToggleGroupItem>
          <ToggleGroupItem value="copy">{m.edit_spot_copy()}</ToggleGroupItem>
          {eyes && <ToggleGroupItem value="eyes">{m.edit_eyes()}</ToggleGroupItem>}
        </ToggleGroup>
        {tool.chosen >= 0 && (
          <IconButton
            label={isOnEyes ? m.edit_eye_delete() : m.edit_spot_delete()}
            shortcut={isOnEyes ? EDITOR_KEYS.removeEye : EDITOR_KEYS.removeSpot}
            onClick={onRemove}
          >
            <Trash2Icon />
          </IconButton>
        )}
        {Boolean(count) && (
          <IconButton
            label={m.edit_spot_show()}
            aria-pressed={tool.shows}
            className="aria-pressed:bg-muted"
            onClick={() => tool.setShows(!tool.shows)}
          >
            <EyeIcon />
          </IconButton>
        )}
      </div>
      {/* An eye tells its size itself. Its room stays for the photo not to move. */}
      <div className={cn(isOnEyes && 'invisible')}>
        <AmountSlider
          label={m.edit_brush_size()}
          value={shown.size}
          neutral={NEW_SPOT_SIZE}
          min={SPOT_SIZES[0]}
          max={SPOT_SIZES[1]}
          disabled={disabled}
          onChange={spots.resize}
          onSettle={spots.settleSize}
        />
      </div>
    </div>
  )
}
