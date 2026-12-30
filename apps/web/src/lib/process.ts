import type { Adjustments, EditStyle, Mask } from '@/lib/api/schema.gen'

import { PROCESS, tidy } from './adjustments'
import { tidyStyle } from './edit-style'

/*
 * How the exposures of an edit change light. Those of a photo, its masks and its style add up, so all of them do it the
 * same way, and the one that was there first decides. The same as in the protocol crate (`process.rs`), and tested
 * against its `process-cases.json`.
 */

/** From which `editing` of the server on it takes an edit that says so. */
const PROCESS_SINCE = 12

/** The `process` of an exposure where there was none, on a server with this `editing`. */
export const newestProcess = (editing: number): number | undefined => (editing >= PROCESS_SINCE ? PROCESS : undefined)

/** What of an edit has exposures. */
interface Exposed {
  adjustments?: Adjustments
  style?: EditStyle
  masks?: readonly Mask[]
}

const areExposed = (masks: readonly Mask[] = []) => masks.some(({ adjustments }) => adjustments?.exposure)

/** The `process` of a further exposure of a photo. */
export const processOf = ({ adjustments, masks }: Exposed, newest: number | undefined): number | undefined =>
  adjustments?.exposure || areExposed(masks) ? adjustments?.process : newest

/** Settings made by hand, with the `process` of a further exposure of the photo if they have one. */
export const exposedBy = (settings: Adjustments, process: number | undefined): Adjustments =>
  settings.exposure ? tidy({ ...settings, process }) : settings

/**
 * What an edit became, its light and colour and its style agreeing with its masks on how exposure changes light:
 * `process` is that of a further exposure before the change. Where nothing has an exposure, no word is left.
 */
export function agreed<T extends Exposed>(edit: T, process: number | undefined): T {
  const { adjustments = {}, style, masks } = edit
  const isExposed = areExposed(masks)
  const settle = (settings: Adjustments = {}) =>
    tidy({ ...settings, process: isExposed ? process : settings.exposure ? settings.process : undefined })
  return {
    ...edit,
    adjustments: settle(adjustments),
    ...(style && { style: tidyStyle({ ...style, own: settle(style.own), fitted: settle(style.fitted) }) }),
  }
}
