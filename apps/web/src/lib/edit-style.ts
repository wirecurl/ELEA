import type { Adjustments, EditStyle, PhotoEdit } from '@/lib/api/schema.gen'

import { styled, tidy, towards, withChanges, withLook, withoutGaps } from './adjustments'
import { laid } from './base'

/*
 * The look or preset in the light and colour of a photo, as it is kept beside them. What its fields mean is defined in
 * the protocol crate (`edit.rs`).
 */

/** A look or preset, or nothing for the correction alone, and how it is laid on. */
export type StyleChoice = Pick<EditStyle, 'adjustments' | 'name' | 'exact'>

/** A style without anything that is neutral, its fields always in the same order. */
export function tidyStyle({ adjustments, name, exact, strength, own, fitted }: EditStyle): EditStyle {
  const settings = (value: Adjustments | undefined) => value && withoutGaps(tidy(value))
  return {
    adjustments: settings(adjustments),
    name: name ?? undefined,
    exact: exact || undefined,
    strength,
    own: settings(own),
    fitted: settings(fitted),
  }
}

export const sameStyle = (a: EditStyle | undefined, b: EditStyle | undefined): boolean =>
  JSON.stringify(a && tidyStyle(a)) === JSON.stringify(b && tidyStyle(b))

/** Light and colour of a photo with its style. */
export const resultOf = ({ own = {}, fitted = {}, strength }: EditStyle): Adjustments => towards(own, fitted, strength)

/** All of a style on light and colour of the user, which became `fitted`. */
export const laidOn = (own: Adjustments, choice: StyleChoice, fitted: Adjustments): EditStyle =>
  tidyStyle({ ...choice, strength: 100, own, fitted })

/** All of a style laid on light and colour of the user exactly as it is, on an edit with this `raw`. */
export const laidExactlyOn = (
  own: Adjustments,
  { adjustments = {}, name }: StyleChoice,
  raw?: PhotoEdit['raw'],
): EditStyle => laidOn(own, { adjustments, name, exact: true }, styled(laid(raw, adjustments), own))

/**
 * The style after the user changed light and colour by hand, which it had made `before`, to `after`. What was changed is
 * the user's own from then on, the same at every strength and under every other style.
 */
export const withOwnChange = (style: EditStyle, before: Adjustments, after: Adjustments): EditStyle =>
  tidyStyle({
    ...style,
    own: withChanges(style.own ?? {}, before, after),
    fitted: withChanges(style.fitted ?? {}, before, after),
  })

/**
 * The style in light and colour. The look of an edit that keeps none beside it, from before there were any or from
 * another app, was laid on exactly.
 */
export function styleIn(adjustments: Adjustments = {}, style?: EditStyle | null): EditStyle | undefined {
  const { look } = adjustments
  if (style || !look) return style ?? undefined
  return {
    ...laidExactlyOn(withLook(adjustments, undefined), { adjustments: { look: { ...look, strength: 100 } } }),
    strength: look.strength,
  }
}

/** Light and colour without the style in them. */
export const ownOf = (adjustments: Adjustments = {}, style?: EditStyle | null): Adjustments => {
  const found = styleIn(adjustments, style)
  return found ? (found.own ?? {}) : adjustments
}
