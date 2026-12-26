import type { Mask } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

type MaskKind = 'gradient' | 'circle' | 'brush'

const MASK_NAMES: Record<MaskKind, () => string> = {
  gradient: m.edit_mask_gradient,
  circle: m.edit_mask_circle,
  brush: m.edit_mask_brush,
}

const kindOf = ({ gradient, circle }: Mask): MaskKind => (gradient ? 'gradient' : circle ? 'circle' : 'brush')

/** What a mask of a photo is called: its kind, and its number among those of that kind. */
export function maskName(masks: readonly Mask[], index: number): string {
  const kind = kindOf(masks[index])
  const number = masks.slice(0, index + 1).filter((mask) => kindOf(mask) === kind).length
  return m.edit_mask_name({ kind: MASK_NAMES[kind](), number })
}
