import type { Adjustments, EditStyle, Mask, PhotoEdit } from '@/lib/api/schema.gen'

import { MAX_AMOUNT, tidy, withoutGaps } from './adjustments'
import { withMask } from './masks'

/*
 * What an edit starts from, the camera's picture or the light on its sensor, and what that means for its temperatures.
 * The same as in the crate `elea-color` (`base.rs`), and tested against its `base-cases.json`.
 */

/** The `raw` of an edit that starts from the light. One without starts from the picture. */
export const RAW_PROCESS = 1
/** From which `editing` of the server on it takes an edit that does. */
export const RAW_SINCE = 13

/** Up to which temperature the light changes as a picture does. */
const FINE = 25
/** What the highest temperature is on the scale of a picture. */
const FURTHEST = 180

type Base = PhotoEdit['raw']

/** What of an edit may ask for other light. */
export interface Lit {
  raw?: Base
  adjustments?: Adjustments
  style?: EditStyle | null
  masks?: readonly Mask[]
}

const within = (temperature: number, most = MAX_AMOUNT) => Math.min(Math.max(temperature, -most), most)

/** The highest temperature that an edit can have, on the scale of a picture. */
export const mostActing = (raw: Base): number => (raw ? FURTHEST : MAX_AMOUNT)

/** What a temperature of an edit is on a picture. */
export function acting(raw: Base, temperature = 0): number {
  if (!raw) return temperature
  const beyond = Math.max(Math.abs(temperature) - FINE, 0) / (MAX_AMOUNT - FINE)
  return temperature + (FURTHEST - MAX_AMOUNT) * beyond ** 2 * Math.sign(temperature)
}

/** Where the slider has to be for a temperature as it is on a picture. */
export function slider(raw: Base, temperature = 0): number {
  const over = Math.abs(temperature) - FINE
  if (!raw || over <= 0) return temperature
  const [far, more] = [MAX_AMOUNT - FINE, FURTHEST - MAX_AMOUNT]
  const beyond = (2 * over) / (far + Math.sqrt(far * far + 4 * more * over))
  return (FINE + far * beyond) * Math.sign(temperature)
}

const withTemperature = (settings: Adjustments, temperature: number): Adjustments =>
  tidy({ ...settings, temperature: temperature || undefined })

/** Settings with the temperature that they have on a picture, for one that is drawn without its light. */
export const actingOn = (raw: Base, settings: Adjustments): Adjustments =>
  raw ? { ...settings, temperature: acting(raw, settings.temperature) } : settings

/** Settings as a preset, whose temperature is always that of a picture. */
export const asPreset = (raw: Base, settings: Adjustments): Adjustments =>
  withTemperature(settings, within(acting(raw, settings.temperature)))

/** A preset as it is laid on an edit. */
export const laid = (raw: Base, preset: Adjustments): Adjustments =>
  raw ? withTemperature(preset, slider(raw, preset.temperature)) : preset

/** Whether settings ask for more light, less or another colour of it than the picture has. */
export const asks = ({ temperature, tint, exposure = 0 }: Adjustments = {}): boolean =>
  Boolean(temperature) || Boolean(tint) || exposure < 0

/** Whether an edit asks for other light than that of the picture, be it only once its style gets stronger or goes. */
export function asksForLight({ adjustments = {}, style, masks = [] }: Lit): boolean {
  const own = [adjustments, ...(style ? [style.own ?? {}, style.fitted ?? {}] : [])]
  return own.some(
    (settings) => asks(settings) || masks.some((mask) => isActive(mask) && asks(withMask(settings, mask))),
  )
}

const isActive = ({ adjustments = {} }: Mask) => Object.values(adjustments).some(Boolean)

/**
 * What an edit starts from after a further change: as before while it asks for other light, and otherwise from the light
 * if that `isThere`.
 */
export const baseAfter = (edit: Lit, isThere: boolean): Base =>
  asksForLight(edit) ? edit.raw : isThere ? RAW_PROCESS : undefined

/** An edit whose light nobody asks for starts from the picture. */
export const settledBase = <T extends Lit>(edit: T): T => ({ ...edit, raw: asksForLight(edit) ? edit.raw : undefined })

/**
 * An edit that starts from `to` and looks as it did, as far as that can be. A picture has no temperature beyond 100, so a
 * light bulb may keep some of its warmth there.
 */
export function carried<T extends Lit>(edit: T, to: Base): T {
  const { raw, adjustments = {}, style, masks } = edit
  if (Boolean(raw) === Boolean(to)) return { ...edit, raw: to }
  const temperatureOf = (settings: Adjustments = {}) => within(slider(to, acting(raw, settings.temperature)))
  const now = temperatureOf(adjustments)
  return {
    ...edit,
    raw: to,
    adjustments: withTemperature(adjustments, now),
    ...(masks && {
      masks: masks.map((mask) => {
        // They add to that of the photo.
        const there = temperatureOf(withMask(adjustments, mask))
        return mask.adjustments?.temperature
          ? { ...mask, adjustments: { ...mask.adjustments, temperature: within(there - now) || undefined } }
          : mask
      }),
    }),
    ...(style && { style: styleTo(style, now, temperatureOf) }),
  }
}

/** The style, which leads to light and colour as it did: at its strength to this temperature. */
function styleTo(style: EditStyle, now: number, temperatureOf: (settings?: Adjustments) => number): EditStyle {
  const part = within(style.strength, MAX_AMOUNT) / MAX_AMOUNT
  let [own, fitted] = [temperatureOf(style.own), temperatureOf(style.fitted)]
  // The scales bend, so what lies between the two moves another way than they do. The nearer one gives way, and the other
  // one only where that comes to an end.
  for (const isFar of part >= 0.5 ? [true, false] : [false, true]) {
    if (isFar && part > 0) fitted = within(own + (now - own) / part)
    if (!isFar && part < 1) own = within(fitted + (now - fitted) / (1 - part))
  }
  return {
    ...style,
    own: withoutGaps(withTemperature(style.own ?? {}, own)),
    fitted: withoutGaps(withTemperature(style.fitted ?? {}, fitted)),
  }
}
