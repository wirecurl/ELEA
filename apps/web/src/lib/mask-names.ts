import type { BrightnessRange, Mask, MaskPart } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

import {
  isAround,
  type Joining,
  joiningOf,
  type MaskAmount,
  MAX_MASKS,
  MAX_PARTS,
  MAX_SHAPES,
  type MaskShape,
  shapesOf,
} from './masks'
import { AMOUNT_NAMES } from './setting-names'

export type MaskKind = 'gradient' | 'circle' | 'brush'

export const MASK_NAMES: Record<MaskKind, () => string> = {
  gradient: m.edit_mask_gradient,
  circle: m.edit_mask_circle,
  brush: m.edit_mask_brush,
}

export const maskAmountName = (name: MaskAmount): string => AMOUNT_NAMES[name]()

export const JOINING_NAMES: Record<Joining, () => string> = {
  add: m.edit_shape_add,
  subtract: m.edit_shape_subtract,
  within: m.edit_shape_within,
}

export const kindOf = ({ gradient, circle }: MaskShape): MaskKind =>
  gradient ? 'gradient' : circle ? 'circle' : 'brush'

/** What a mask of a photo is called: its kind, and its number among those of that kind. */
export function maskName(masks: readonly Mask[], index: number): string {
  const kind = kindOf(masks[index])
  const number = masks.slice(0, index + 1).filter((mask) => kindOf(mask) === kind).length
  return m.edit_mask_name({ kind: MASK_NAMES[kind](), number })
}

/** What the shapes of a mask are called: what each does, its kind, and its number where that alone does not tell. */
export function shapeNames(mask: Mask): string[] {
  const names = shapesOf([mask]).map((shape: MaskPart, index) => {
    const kind = MASK_NAMES[kindOf(shape)]()
    return index === 0 ? kind : m.edit_shape_name({ joining: JOINING_NAMES[joiningOf(shape)](), kind })
  })
  return names.map((name, index) =>
    names.filter((other) => other === name).length === 1
      ? name
      : m.edit_mask_name({ kind: name, number: names.slice(0, index + 1).filter((other) => other === name).length }),
  )
}

/** What is to be said of a shape beside its name. */
export const shapeNote = (shape: MaskPart): string | undefined =>
  isAround(shape) ? m.edit_shape_inverted() : undefined

/** What a brightness range leaves of a mask. */
export function rangeWords({ low, high, inverted }: BrightnessRange): string {
  if (inverted) {
    if (low === 0 && high === 100) return m.edit_mask_nothing()
    if (high === 100) return m.edit_mask_but_bright()
    return low === 0 ? m.edit_mask_but_dark() : m.edit_mask_but_medium()
  }
  if (high === 100) return m.edit_mask_bright()
  return low === 0 ? m.edit_mask_dark() : m.edit_mask_medium()
}

/** What stands in the way of another mask or shape. */
export type Full = 'masks' | 'parts' | 'shapes'

const FULL: Record<Full, () => string> = {
  masks: () => m.edit_masks_most({ count: MAX_MASKS }),
  parts: () => m.edit_shapes_most({ count: MAX_PARTS + 1 }),
  shapes: () => m.edit_shapes_most_all({ count: MAX_SHAPES }),
}

/** Why there can be no more. */
export const fullWords = (full: Full): string => FULL[full]()
