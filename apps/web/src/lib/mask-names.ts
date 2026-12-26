import type { BrightnessRange, Mask } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

import type { MaskAmount } from './masks'
import { AMOUNT_NAMES } from './setting-names'

export type MaskKind = 'gradient' | 'circle' | 'brush'

export const MASK_NAMES: Record<MaskKind, () => string> = {
  gradient: m.edit_mask_gradient,
  circle: m.edit_mask_circle,
  brush: m.edit_mask_brush,
}

export const maskAmountName = (name: MaskAmount): string => AMOUNT_NAMES[name]()

const kindOf = ({ gradient, circle }: Mask): MaskKind => (gradient ? 'gradient' : circle ? 'circle' : 'brush')

/** What a mask of a photo is called: its kind, and its number among those of that kind. */
export function maskName(masks: readonly Mask[], index: number): string {
  const kind = kindOf(masks[index])
  const number = masks.slice(0, index + 1).filter((mask) => kindOf(mask) === kind).length
  return m.edit_mask_name({ kind: MASK_NAMES[kind](), number })
}

/** What a brightness range leaves of a mask. */
export function rangeWords({ low, high }: BrightnessRange): string {
  if (high === 100) return m.edit_mask_bright()
  return low === 0 ? m.edit_mask_dark() : m.edit_mask_medium()
}
