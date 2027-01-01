import { useState } from 'react'

import type { BrushStroke, Mask, MaskPart, MaskSubject } from '@/lib/api/schema.gen'
import type { Full } from '@/lib/mask-names'
import { newShape } from '@/lib/mask-shape'
import {
  hasShape,
  invertedMask,
  joinedAs,
  type Joining,
  type MaskShape,
  MAX_MASKS,
  MAX_PARTS,
  MAX_SHAPES,
  shapeAt,
  shapesOf,
  withShape,
} from '@/lib/masks'
import type { Draft, Size } from '@/lib/photo-edit'
import { type Brush, BRUSH_SIZES, NEW_BRUSH, roomIn } from '@/lib/stroke'

/** One shape of a mask, by where they are among theirs. */
interface Place {
  mask: number
  shape: number
}

/** A shape the first stroke of a brush is to begin; before that it would be one of nothing. */
interface Begun extends Place {
  /** Only for a further shape of a mask that is there. */
  joining?: Joining
}

export interface MaskTool {
  masks: readonly Mask[]
  /** Which mask is chosen, -1 when there is none, and the one after the last while a brush is to begin that. */
  chosen: number
  /** The chosen one as it is; nothing yet while a brush is to begin it. */
  mask: Mask | undefined
  /** Which of its shapes is chosen. */
  index: number
  /** The mask with the shape a brush is to begin. */
  drawn: Mask | undefined
  shape: MaskPart | undefined
  /** Whether a brush is to begin a mask, or a shape of the chosen one. */
  begins: 'mask' | 'shape' | undefined
  brush: Brush
  setBrush: (brush: Brush) => void
  resizeBrush: (steps: number) => void
  /** Whether the brush has the pointer over the photo. */
  paints: boolean
  setPaints: (paints: boolean) => void
  /** How many points another stroke may have. */
  room: number
  /** Whether the photo shows where the mask is. */
  showsArea: boolean
  setShowsArea: (shows: boolean) => void
  /** Whether it shows that for as long as something about it changes. */
  isMoving: boolean
  setMoving: (moves: boolean) => void
  /** What is in the way of a new mask, or of a further shape of the chosen one. */
  full: Record<'mask' | 'shape', Full | undefined>
  canDuplicate: boolean
  choose: (mask: number, shape?: number) => void
  /** `subject` is what was changed: changes of the same thing in a row are one step. */
  change: (next: Partial<Mask>, subject?: string) => void
  setShape: (shape: MaskPart, subject?: string) => void
  /** With `joining` a further shape of the chosen mask, else a mask. */
  add: (kind: 'gradient' | 'circle', joining?: Joining) => void
  /** What is found in a map, or all but that. */
  addSubject: (subject: MaskSubject, isBackground: boolean, joining?: Joining) => void
  beginBrush: (joining?: Joining) => void
  addStroke: (stroke: BrushStroke) => void
  invert: () => void
  duplicate: () => void
  /** The chosen shape, or all of the mask when that is its own. */
  removeShape: () => void
  removeMask: () => void
}

const NO_MASKS: readonly Mask[] = []

/** The masks of a photo, which of them and of their shapes is chosen, and what can be done with it. */
export function useMasks({
  draft,
  size,
  onMasks,
  onChoose,
}: {
  draft: Draft | undefined
  size: Size | undefined
  onMasks: (masks: readonly Mask[], subject?: string) => void
  onChoose: () => void
}): MaskTool {
  const [picked, setPicked] = useState<Place>({ mask: 0, shape: 0 })
  const [begun, setBegun] = useState<Begun>()
  const [heldBrush, setBrush] = useState(NEW_BRUSH)
  // A shape of strokes alone has nothing else to do with the pointer.
  const [asked, setPaints] = useState<boolean>()
  const [showsArea, setShowsArea] = useState(false)
  const [isMoving, setMoving] = useState(false)

  const masks = draft?.masks ?? NO_MASKS
  const count = (index: number) => shapesOf(masks.slice(index, index + 1)).length
  const begins = beginsNow()
  // The last one when the one that was picked is gone.
  const chosen = begins ? (begun?.mask ?? 0) : Math.min(picked.mask, masks.length - 1)
  const mask: Mask | undefined = begins === 'mask' ? {} : chosen < 0 ? undefined : masks[chosen]
  const index = begins ? (begun?.shape ?? 0) : Math.max(Math.min(picked.shape, count(chosen) - 1), 0)
  const drawn = mask && begun?.joining && begins ? withShape(mask, index, joinedAs({}, begun.joining)) : mask
  const shape = drawn && shapeAt(drawn, index)

  function beginsNow(): MaskTool['begins'] {
    if (!begun) return undefined
    if (!begun.joining) return begun.mask === masks.length ? 'mask' : undefined
    return begun.mask < masks.length && begun.shape === count(begun.mask) ? 'shape' : undefined
  }

  const shapes = shapesOf(masks).length
  const allShapes = (more: number): Full | undefined => (shapes + more > MAX_SHAPES ? 'shapes' : undefined)
  const full = {
    mask: masks.length >= MAX_MASKS ? 'masks' : allShapes(1),
    shape: count(chosen) > MAX_PARTS ? 'parts' : allShapes(1),
  } as const

  const choose = (to: number, part = 0) => {
    onChoose()
    setPicked({ mask: to, shape: part })
    setBegun(undefined)
    setPaints(undefined)
  }
  /** The mask in the place of the chosen one, or after the last. */
  const put = (next: Mask, subject?: string) =>
    onMasks(masks.toSpliced(chosen, 1, next), subject && `masks.${chosen}.${subject}`)
  const setShape = (next: MaskPart, subject?: string) =>
    drawn && put(withShape(drawn, index, next), subject && `${index}.${subject}`)
  const append = (added: Mask) => {
    onMasks([...masks, added])
    choose(masks.length)
    setShowsArea(true)
  }
  const place = (added: MaskShape, joining?: Joining) => {
    if (!joining) return append(added)
    if (!mask) return
    put(withShape(mask, count(chosen), joining === 'add' ? added : joinedAs(added, joining)))
    choose(chosen, count(chosen))
    setShowsArea(true)
  }
  const removeMask = () => {
    onMasks(masks.toSpliced(chosen, 1))
    choose(Math.max(chosen - 1, 0))
  }

  return {
    masks,
    chosen,
    mask,
    index,
    drawn,
    shape,
    begins,
    // There is nothing to erase yet.
    brush: begins ? { ...heldBrush, erases: false } : heldBrush,
    setBrush,
    resizeBrush: (steps) =>
      setBrush((held) => ({ ...held, size: Math.min(Math.max(held.size + steps, BRUSH_SIZES[0]), BRUSH_SIZES[1]) })),
    paints: shape !== undefined && (asked ?? !hasShape(shape)),
    setPaints,
    room: roomIn(masks, shape),
    showsArea,
    setShowsArea,
    isMoving,
    setMoving,
    full,
    canDuplicate: full.mask === undefined && allShapes(count(chosen)) === undefined,
    choose,
    change: (next, subject) => mask && put({ ...mask, ...next }, subject),
    setShape,
    add: (kind, joining) => {
      if (draft && size) place(newShape(kind, draft, size), joining)
    },
    addSubject: (subject, isBackground, joining) =>
      place({ subject, ...(isBackground && { inverted: true }) }, joining),
    beginBrush: (joining) => {
      if (!draft) return
      const place = joining ? { mask: chosen, shape: count(chosen) } : { mask: masks.length, shape: 0 }
      choose(place.mask, place.shape)
      setBegun({ ...place, joining })
      setShowsArea(true)
    },
    addStroke: (stroke) => {
      if (!shape) return
      setShape({ ...shape, strokes: [...(shape.strokes ?? []), stroke] })
      if (begins) setBrush((held) => ({ ...held, erases: false }))
    },
    invert: () => mask && put(invertedMask(mask)),
    duplicate: () => mask && append(mask),
    removeShape: () => {
      if (!mask || index === 0) return removeMask()
      put({ ...mask, parts: mask.parts?.toSpliced(index - 1, 1) })
      choose(chosen, index - 1)
    },
    removeMask,
  }
}
