import type { Adjustments, EditHistoryEntry, EditStyle, Mask, PhotoEdit } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

import { AMOUNTS, isNeutral, tidy } from './adjustments'
import { asks } from './base'
import { ownOf, sameStyle, styleIn } from './edit-style'
import {
  type Draft,
  draftOf,
  type EditState,
  mirror,
  pixelsOf,
  sameEdit,
  sameShape,
  sameState,
  settingsOf,
  type Size,
  tiltOf,
  turn,
  turnedSize,
  UNEDITED,
} from './photo-edit'
import { formatDateTime } from './format'
import { IMPROVEMENT_NAMES } from './improvement-words'
import { type Improved, improvementIn, type Laid } from './improvements'
import { kindOf, MASK_NAMES, maskName } from './mask-names'
import { type Joining, joiningOf, MASK_AMOUNTS, sameMasks, sameSubject } from './masks'
import { NO_EYES, sameEyes } from './retouch/eyes'
import { NO_SPOTS, sameSpots } from './retouch/spots'
import { styleName } from './presets'
import { AMOUNT_NAMES } from './setting-names'

const signed = (value: number) =>
  new Intl.NumberFormat(getLocale(), { maximumFractionDigits: 2, signDisplay: 'exceptZero' }).format(value)
const plain = (value: number, options: Intl.NumberFormatOptions = {}) =>
  new Intl.NumberFormat(getLocale(), { maximumFractionDigits: 1, ...options }).format(value)

const RATIOS = [
  [1, 1],
  [4, 3],
  [3, 2],
  [16, 9],
] as const
/** How far a crop in whole pixels may be off its ratio. */
const NEAR_RATIO = 0.005

/** The ratio a crop has, such as "4:3", upright "3:4". */
function ratioOf({ crop, quarterTurns }: PhotoEdit, size: Size): string | undefined {
  const { width, height } = pixelsOf(crop, turnedSize(size, quarterTurns))
  const found = RATIOS.find(
    ([long, short]) => Math.abs(Math.max(width, height) / Math.min(width, height) / (long / short) - 1) < NEAR_RATIO,
  )
  return found && (width < height ? found.toReversed() : found).join(':')
}

const isWhole = ({ crop }: PhotoEdit) => sameEdit({ ...UNEDITED, crop }, UNEDITED)

/** What changed in how the photo lies and what of it is left. */
function geometryWords(before: PhotoEdit, after: PhotoEdit, size: Size): string[] {
  const words: string[] = []
  // A crop goes along with the photo when it is turned or mirrored, which is no change of its own.
  let lying: Draft = draftOf(before, size)
  const uncropped = { ...lying, area: UNEDITED.crop }
  if (sameShape(settingsOf(uncropped, size), before)) lying = uncropped
  if (before.mirrored !== after.mirrored) {
    lying = mirror(lying)
    words.push(m.history_mirrored())
  }
  if (lying.quarterTurns !== after.quarterTurns) words.push(m.history_turned())
  while (lying.quarterTurns !== after.quarterTurns) lying = turn(lying, 1)
  if (lying.straighten !== after.straighten) {
    words.push(
      after.straighten === 0
        ? m.history_straightened_not()
        : m.history_straightened({
            degrees: plain(after.straighten, { style: 'unit', unit: 'degree', unitDisplay: 'narrow' }),
          }),
    )
    lying = { ...lying, straighten: after.straighten }
  }
  const [tilted, wanted] = [tiltOf(lying), tiltOf(after)]
  if (tilted.vertical !== wanted.vertical || tilted.horizontal !== wanted.horizontal) {
    const ways = [
      { name: m.edit_perspective_vertical(), value: wanted.vertical },
      { name: m.edit_perspective_horizontal(), value: wanted.horizontal },
    ].filter(({ value }) => value !== 0)
    words.push(
      ways.length === 0
        ? m.history_perspective_not()
        : m.history_perspective({
            ways: ways.map(({ name, value }) => m.history_amount({ name, value: signed(value) })).join(' / '),
          }),
    )
    lying = { ...lying, perspective: after.perspective ?? {} }
  }
  // Straightening and a perspective narrow a crop by themselves, and going back does not widen one made by hand.
  if (!sameShape(settingsOf(lying, size), after)) {
    const ratio = ratioOf(after, size)
    if (isWhole(after)) words.push(m.history_cropped_not())
    else words.push(ratio === undefined ? m.history_cropped() : m.history_cropped_to({ ratio }))
  }
  return words
}

function kindWords(style: EditStyle): string {
  const name = styleName(style)
  if (isNeutral(style.adjustments)) return name
  return typeof style.name === 'string' || !style.adjustments?.look
    ? m.history_preset({ name })
    : m.history_look({ name })
}

/** Which style it is and, unless it is all of it, how strong. */
export function styleWords(style: EditStyle): string {
  const { exact, strength } = style
  return [
    kindWords(style),
    ...(strength < 100 ? [m.history_strength({ strength: plain(strength, { maximumFractionDigits: 0 }) })] : []),
    ...(exact ? [m.history_exact()] : []),
  ].join(', ')
}

/** Whether the light in an edit comes from somewhere else than before, which looks different with the same settings. */
const isOfOtherLight = (before: PhotoEdit, after: PhotoEdit) => Boolean(before.raw) !== Boolean(after.raw)

/** Whether a setting is one of those that this shows in. */
const isLight = (field: string, settings: Pick<Adjustments, 'exposure' | 'temperature' | 'tint'> = {}) =>
  (field === 'temperature' && asks({ temperature: settings.temperature })) ||
  (field === 'tint' && asks({ tint: settings.tint })) ||
  (field === 'exposure' && asks({ exposure: settings.exposure }))

/** What of light and colour the user changed by hand, with the value it has now. */
function colourWords(before: EditState, after: EditState): string[] {
  const [old, next] = [before, after].map(({ edit, style }) => tidy(ownOf(edit.adjustments, style)))
  const shown = tidy(after.edit.adjustments ?? {})
  const isOther = isOfOtherLight(before.edit, after.edit)
  // An exposure may also be another one in the way it changes light.
  const told = (own: Adjustments, field: keyof Adjustments) =>
    field === 'exposure' && own.exposure ? [own.exposure, own.process] : own[field]
  const differs = (field: keyof Adjustments) =>
    JSON.stringify(told(old, field)) !== JSON.stringify(told(next, field)) || (isOther && isLight(field, shown))
  return [
    ...AMOUNTS.filter(differs).map((name) =>
      m.history_amount({ name: AMOUNT_NAMES[name](), value: signed(shown[name] ?? 0) }),
    ),
    ...(differs('sharpness')
      ? [m.history_amount({ name: m.edit_sharpness(), value: signed(shown.sharpness?.amount ?? 0) })]
      : []),
    ...(differs('vignette')
      ? [m.history_amount({ name: m.edit_vignette(), value: signed(shown.vignette?.amount ?? 0) })]
      : []),
    ...(differs('grain') ? [m.history_amount({ name: m.edit_grain(), value: signed(shown.grain?.amount ?? 0) })] : []),
    ...(differs('curves') ? [m.edit_curve()] : []),
    ...(differs('ranges') ? [m.edit_ranges()] : []),
    ...(differs('grading') ? [m.edit_grading()] : []),
  ]
}

const IMPROVED = ['sky', 'subject'] as const satisfies Improved[]

/** What changed about the improvements of a photo, unless other masks changed as well. */
function improvementWords(before: PhotoEdit, after: PhotoEdit): string[] {
  const [was, is] = [before, after].map(({ masks = [], raw }) => {
    const laid = IMPROVED.map((improved) => improvementIn(masks, improved, raw))
    const own = laid.flatMap((one) => one?.masks ?? [])
    return { laid, others: masks.filter((_, index) => !own.includes(index)) }
  })
  if (!sameMasks(was.others, is.others)) return []
  const nameOf = ({ improvement, subject: { kind = 'subject' } }: Laid) =>
    m.history_improvement({ of: MASK_NAMES[kind](), name: IMPROVEMENT_NAMES[improvement]() })
  return is.laid.flatMap((next, index) => {
    const old = was.laid[index]
    if (!next) return old ? [m.history_mask_removed({ name: nameOf(old) })] : []
    const isSame =
      old?.improvement === next.improvement && old.strength === next.strength && sameSubject(old.subject, next.subject)
    return isSame ? [] : [`${nameOf(next)}, ${m.history_strength({ strength: plain(next.strength) })}`]
  })
}

/** What changed about the masks of a photo. */
function maskWords(before: PhotoEdit, after: PhotoEdit): string[] {
  const improvements = improvementWords(before, after)
  if (improvements.length > 0) return improvements
  const [old, next] = [before.masks ?? [], after.masks ?? []]
  if (next.length > old.length) {
    return next.slice(old.length).map((_, index) => m.history_mask_added({ name: maskName(next, old.length + index) }))
  }
  if (next.length < old.length) {
    let kept = 0
    const removed = old.flatMap((mask, index) => {
      if (kept === next.length || !sameMasks([mask], [next[kept]])) return [maskName(old, index)]
      kept += 1
      return []
    })
    return removed.slice(0, old.length - next.length).map((name) => m.history_mask_removed({ name }))
  }
  return next.flatMap((mask, index) => {
    const was = old[index]
    const isOther = isOfOtherLight(before, after)
    if (sameMasks([mask], [was]) && !(isOther && asks(mask.adjustments))) return []
    const name = maskName(next, index)
    const changed = MASK_AMOUNTS.filter(
      (amount) =>
        (mask.adjustments?.[amount] ?? 0) !== (was.adjustments?.[amount] ?? 0) ||
        (isOther && isLight(amount, mask.adjustments)),
    )
    if (changed.length === 0) return shapeWords(was, mask, name)
    return changed.map((amount) =>
      m.history_mask_amount({ name, amount: AMOUNT_NAMES[amount](), value: signed(mask.adjustments?.[amount] ?? 0) }),
    )
  })
}

const JOINED: Record<Joining, (words: { name: string; shape: string }) => string> = {
  add: m.history_shape_added,
  subtract: m.history_shape_subtracted,
  within: m.history_shape_within,
}

/** What changed about a mask that changes light and colour as before. */
function shapeWords(before: Mask, after: Mask, name: string): string[] {
  const [old, next] = [before.parts ?? [], after.parts ?? []]
  if (next.length > old.length) {
    return next.slice(old.length).map((shape) => JOINED[joiningOf(shape)]({ name, shape: MASK_NAMES[kindOf(shape)]() }))
  }
  if (next.length < old.length) {
    const first = next.findIndex((shape, index) => !sameMasks([{ parts: [shape] }], [{ parts: [old[index]] }]))
    const from = first < 0 ? next.length : first
    return old
      .slice(from, from + old.length - next.length)
      .map((shape) => m.history_shape_removed({ name, shape: MASK_NAMES[kindOf(shape)]() }))
  }
  return [m.history_mask_changed({ name })]
}

/** What changed about the spots of a photo. */
function spotWords(before: PhotoEdit, after: PhotoEdit): string[] {
  const [old, next] = [before, after].map(({ retouch = NO_SPOTS }) => retouch)
  if (sameSpots(old, next)) return []
  const count = Math.abs(next.length - old.length)
  if (count === 0) return [m.history_spot_changed()]
  const told = { count, shown: plain(count) }
  return [next.length > old.length ? m.history_spots_added(told) : m.history_spots_removed(told)]
}

/** What changed about the red eyes of a photo. */
function eyeWords(before: PhotoEdit, after: PhotoEdit): string[] {
  const [old, next] = [before, after].map(({ eyes = NO_EYES }) => eyes)
  if (sameEyes(old, next)) return []
  const count = Math.abs(next.length - old.length)
  if (count === 0) return [m.history_eye_changed()]
  const told = { count, shown: plain(count) }
  return [next.length > old.length ? m.history_eyes_added(told) : m.history_eyes_removed(told)]
}

/** Two phrases say what it was about; more would only be long. */
const PHRASES = 2

function joined(phrases: string[]): string {
  const shown = phrases.slice(0, PHRASES).join(', ')
  const count = phrases.length - PHRASES
  return count > 0 ? m.history_more({ phrases: shown, count: plain(count) }) : shown || m.history_nothing()
}

/** The style of a state in words when it is another than before. */
function newStyleWords(before: EditState, after: EditState): string[] {
  const [old, next] = [before, after].map(({ edit, style }) => styleIn(edit.adjustments, style))
  if (sameStyling(old, next)) return []
  if (!next) return [m.history_look_not()]
  // Without a style beside it nobody chose to have its look exactly.
  return [styleWords({ ...next, exact: after.style?.exact })]
}

/** Whether two styles are the same whatever is changed beside them. */
const sameStyling = (a: EditStyle | undefined, b: EditStyle | undefined) =>
  sameStyle(a && { ...a, own: undefined, fitted: undefined }, b && { ...b, own: undefined, fitted: undefined })

/** A state the photo was in, and when it was saved. */
interface Version extends EditState {
  createdAt: string
}

/**
 * What an edit changed, in a few words. `name` is the preset it applied, which says all there is of an edit that keeps
 * no style. A change of several things at once that leads to one of the `earlier` versions was a way back to it.
 */
export function changeWords(
  before: EditState,
  after: EditState,
  size: Size,
  name?: string | null,
  earlier: readonly Version[] = [],
): string {
  if (sameEdit(after.edit, UNEDITED) && !sameEdit(before.edit, UNEDITED)) return m.history_reset()
  const geometry = geometryWords(before.edit, after.edit, size)
  if (typeof name === 'string' && !after.style) return joined([m.history_preset({ name }), ...geometry])
  const phrases = [
    ...newStyleWords(before, after),
    ...geometry,
    ...colourWords(before, after),
    ...maskWords(before.edit, after.edit),
    ...spotWords(before.edit, after.edit),
    ...eyeWords(before.edit, after.edit),
  ]
  const back = phrases.length > 1 ? earlier.findLast((version) => sameState(version, after)) : undefined
  return back ? m.history_back({ date: formatDateTime(back.createdAt) }) : joined(phrases)
}

/** One state of a photo in its history. */
export interface HistoryStep extends EditState {
  title: string
}

export interface HistoryVersion extends HistoryStep {
  entry: EditHistoryEntry
  /** What it went through before it was saved, unless that was a single step. */
  steps: HistoryStep[]
}

function titleOf(
  { action, name, style }: EditHistoryEntry,
  before: EditState,
  after: EditState,
  size: Size,
  earlier: readonly Version[],
): string {
  if (action === 'copied') return style ? m.history_copied_style({ style: styleWords(style) }) : m.history_copied()
  if (action === 'reset') return m.history_reset()
  if (action === 'undone') return m.history_undone()
  if (action === 'takenOver') return m.history_taken_over()
  return changeWords(before, after, size, name, action === 'edited' ? earlier : [])
}

/** The saved versions of a photo in words, in the order they came. */
export function versionsOf(entries: readonly EditHistoryEntry[], size: Size): HistoryVersion[] {
  const versions: HistoryVersion[] = []
  const earlier: Version[] = []
  let before: EditState = { edit: UNEDITED }
  for (const entry of entries) {
    const after = { edit: entry.edit ?? UNEDITED, style: entry.style }
    const title = titleOf(entry, before, after, size, earlier)
    versions.push({ entry, ...after, title, steps: stepsOf(entry, before, size) })
    earlier.push({ ...after, createdAt: entry.createdAt })
    before = after
  }
  return versions
}

function stepsOf({ steps }: EditHistoryEntry, start: EditState, size: Size): HistoryStep[] {
  if (steps.length < 2) return []
  let before = start
  return steps.map(({ edit, style, name }) => {
    const after = { edit, style }
    const title = changeWords(before, after, size, name)
    before = after
    return { title, ...after }
  })
}

/** Who saved a state and when. */
export const historyDetail = ({
  author,
  createdAt,
  undone,
}: Pick<EditHistoryEntry, 'author' | 'createdAt' | 'undone'>) =>
  [
    author?.name ?? m.history_author_gone(),
    formatDateTime(createdAt),
    ...(undone ? [m.history_undone_since()] : []),
  ].join(' · ')
