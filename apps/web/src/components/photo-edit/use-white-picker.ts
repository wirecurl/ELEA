import { useState } from 'react'
import { toast } from 'sonner'

import { partOf, sizeOf, type Source } from '@/lib/color/painter'
import { patchAround, type Unpicked, whiteOf } from '@/lib/color/pick'
import { spaceOf } from '@/lib/color/source-space'
import { m } from '@/paraglide/messages'

const REASONS: Record<Unpicked, () => string> = {
  tooBright: m.edit_white_bright,
  tooDark: m.edit_white_dark,
  tooColourful: m.edit_white_colourful,
}

export interface WhitePicker {
  /** Whether the next tap on the photo says what is grey. */
  isOn: boolean
  toggle: () => void
  stop: () => void
  /** Takes what lies at a place, in parts of the longer side of the photo. */
  pick: (place: readonly number[]) => void
}

/** Finds the white balance by something grey in `photo`, which has no light and colour yet. */
export function useWhitePicker(
  photo: Source | undefined,
  onFound: (white: { temperature: number; tint: number }) => void,
): WhitePicker {
  const [isOn, setIsOn] = useState(false)
  return {
    isOn,
    toggle: () => setIsOn((held) => !held),
    stop: () => setIsOn(false),
    pick: (place) => {
      const patch = photo && patchAround(place, sizeOf(photo))
      const pixels = patch && partOf(photo, patch)
      if (!pixels) return
      const found = whiteOf(pixels.data, spaceOf(photo))
      if ('unpicked' in found) {
        // Another place may do.
        toast.info(REASONS[found.unpicked](), { id: 'white' })
        return
      }
      toast.dismiss('white')
      setIsOn(false)
      onFound(found)
    },
  }
}
