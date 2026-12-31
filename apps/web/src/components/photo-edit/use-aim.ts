import { useRef, useState } from 'react'

import type { Adjustments, PhotoEdit } from '@/lib/api/schema.gen'
import { MAX_AMOUNT, withRange } from '@/lib/adjustments'
import { actingOn } from '@/lib/base'
import type { RangeName } from '@/lib/color/color'
import { partOf, sizeOf, type Source } from '@/lib/color/painter'
import { aimOf, patchAround } from '@/lib/color/pick'
import { spaceOf } from '@/lib/color/source-space'

export const RANGE_PARTS = ['hue', 'saturation', 'luminance'] as const
export type RangePart = (typeof RANGE_PARTS)[number]

/** What a drag over the photo changes: what of a range, what that was at first and how far it goes along. */
interface Held {
  part: RangePart
  ranges: { range: RangeName; from: number; share: number }[]
}

export interface AimTool {
  /** Whether a drag over the photo changes the colour ranges of what it begins on. */
  isOn: boolean
  toggle: () => void
  stop: () => void
  /** Which part of them. */
  part: RangePart
  setPart: (part: RangePart) => void
  /** The range whose sliders show. */
  range: RangeName
  setRange: (range: RangeName) => void
  /** Those of what was pressed last: none where there is no colour, and `undefined` before that. */
  aimed: readonly RangeName[] | undefined
  /** Takes hold of what lies at a place, in parts of the longer side of the photo. Says whether there is a colour. */
  begin: (place: readonly number[]) => boolean
  /** Changes it by so much from what it was. */
  move: (by: number) => void
  end: () => void
}

/** Changes the colour ranges of what is pressed in `photo`, which has no light and colour yet. */
export function useAim({
  photo,
  adjustments,
  raw,
  onAdjust,
  onSettle,
}: {
  photo: Source | undefined
  adjustments: Adjustments
  raw: PhotoEdit['raw']
  onAdjust: (adjustments: Adjustments, subject: string) => void
  onSettle: () => void
}): AimTool {
  const [isOn, setIsOn] = useState(false)
  const [part, setPart] = useState<RangePart>('saturation')
  const [range, setRange] = useState<RangeName>('red')
  const [aimed, setAimed] = useState<readonly RangeName[]>()
  const held = useRef<Held>(undefined)
  const turn = (next: boolean) => {
    setIsOn(next)
    setAimed(undefined)
    held.current = undefined
  }
  return {
    isOn,
    toggle: () => turn(!isOn),
    stop: () => turn(false),
    part,
    setPart,
    range,
    setRange,
    aimed,
    begin: (place) => {
      const patch = photo && patchAround(place, sizeOf(photo))
      const pixels = patch && partOf(photo, patch)
      if (!pixels) return false
      const aim = aimOf(pixels.data, spaceOf(photo), actingOn(raw, adjustments))
      const hit = aim ? [{ range: aim.range, share: 1 }, ...(aim.beside ? [aim.beside] : [])] : []
      const from = (name: RangeName) => adjustments.ranges?.[name]?.[part] ?? 0
      held.current = { part, ranges: hit.map(({ range: name, share }) => ({ range: name, share, from: from(name) })) }
      setAimed(hit.map(({ range: name }) => name))
      if (aim) setRange(aim.range)
      return aim !== undefined
    },
    move: (by) => {
      const { part: changed, ranges = [] } = held.current ?? {}
      if (!changed || ranges.length === 0) return
      const next = ranges.reduce((settings, { range: name, from, share }) => {
        const value = Math.min(Math.max(Math.round(from + by * share), -MAX_AMOUNT), MAX_AMOUNT)
        return withRange(settings, name, { [changed]: value })
      }, adjustments)
      onAdjust(next, `ranges.${ranges[0].range}.${changed}`)
    },
    end: () => {
      held.current = undefined
      onSettle()
    },
  }
}
