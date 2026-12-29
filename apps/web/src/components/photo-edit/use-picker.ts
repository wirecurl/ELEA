import { useState } from 'react'
import { toast } from 'sonner'

import { partOf, sizeOf, type Source } from '@/lib/color/painter'
import { patchAround, type Unpicked } from '@/lib/color/pick'
import { spaceOf } from '@/lib/color/source-space'
import type { Space } from '@/lib/color/space'
import { m } from '@/paraglide/messages'

const REASONS: Record<Unpicked, () => string> = {
  tooBright: m.edit_white_bright,
  tooDark: m.edit_white_dark,
  tooColourful: m.edit_white_colourful,
}

export interface Picker {
  /** Whether the next tap on the photo picks something. */
  isOn: boolean
  toggle: () => void
  stop: () => void
  /** Takes what lies at a place, in parts of the longer side of the photo. */
  pick: (place: readonly number[]) => void
}

/**
 * Lets a tap find something in `photo`, which has no light and colour yet. Where there is nothing to `find`, it tells the
 * reason in the notice `id` and waits for another tap.
 */
export function usePicker<Found extends object>({
  id,
  photo,
  find,
  onFound,
}: {
  id: string
  photo: Source | undefined
  find: (pixels: Uint8ClampedArray, space: Space) => Found | { unpicked: Unpicked }
  onFound: (found: Found) => void
}): Picker {
  const [isOn, setIsOn] = useState(false)
  return {
    isOn,
    toggle: () => setIsOn((held) => !held),
    stop: () => setIsOn(false),
    pick: (place) => {
      const patch = photo && patchAround(place, sizeOf(photo))
      const pixels = patch && partOf(photo, patch)
      if (!pixels) return
      const found = find(pixels.data, spaceOf(photo))
      if ('unpicked' in found) {
        // Another place may do.
        toast.info(REASONS[found.unpicked](), { id })
        return
      }
      toast.dismiss(id)
      setIsOn(false)
      onFound(found)
    },
  }
}
