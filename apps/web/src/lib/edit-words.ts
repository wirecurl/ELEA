import type { Adjustments, EditHistoryEntry, PhotoEdit } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

import { COLOUR, LIGHT, tidy } from './adjustments'
import {
  type Draft,
  draftOf,
  mirror,
  pixelsOf,
  sameEdit,
  settingsOf,
  type Size,
  turn,
  turnedSize,
  UNEDITED,
} from './photo-edit'
import { formatDateTime } from './format'
import { lookName } from './presets'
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
  let lying: Draft = draftOf({ ...before, adjustments: undefined }, size)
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
  // Straightening narrows the crop by itself, and going back widens it.
  const alone = settingsOf(lying, size)
  if (!sameEdit(alone, { ...after, adjustments: undefined })) {
    const ratio = ratioOf(after, size)
    if (isWhole(after)) words.push(m.history_cropped_not())
    else words.push(ratio === undefined ? m.history_cropped() : m.history_cropped_to({ ratio }))
  }
  return words
}

function lookWords(look: Adjustments['look']): string {
  if (!look) return m.history_look_not()
  const name = lookName(look)
  return look.strength === 100
    ? m.history_look({ name })
    : m.history_look_strength({ name, strength: plain(look.strength, { maximumFractionDigits: 0 }) })
}

function colourWords(before: Adjustments = {}, after: Adjustments = {}): string[] {
  const [old, next] = [tidy(before), tidy(after)]
  const differs = (field: keyof Adjustments) => JSON.stringify(old[field]) !== JSON.stringify(next[field])
  return [
    ...(differs('look') ? [lookWords(next.look)] : []),
    ...[...LIGHT, ...COLOUR]
      .filter(differs)
      .map((name) => m.history_amount({ name: AMOUNT_NAMES[name](), value: signed(next[name] ?? 0) })),
    ...(differs('curves') ? [m.edit_curve()] : []),
    ...(differs('ranges') ? [m.edit_ranges()] : []),
    ...(differs('grading') ? [m.edit_grading()] : []),
  ]
}

/** Two phrases say what it was about; more would only be long. */
const PHRASES = 2

function joined(phrases: string[]): string {
  const shown = phrases.slice(0, PHRASES).join(', ')
  const count = phrases.length - PHRASES
  return count > 0 ? m.history_more({ phrases: shown, count: plain(count) }) : shown || m.history_nothing()
}

/** A state the photo was in, and when it was saved. */
interface Version {
  edit: PhotoEdit
  createdAt: string
}

/**
 * What an edit changed, in a few words. `name` is the preset it applied. A change of several things at once that leads
 * to one of the `earlier` versions was a way back to it.
 */
export function changeWords(
  before: PhotoEdit,
  after: PhotoEdit,
  size: Size,
  name?: string | null,
  earlier: readonly Version[] = [],
): string {
  if (sameEdit(after, UNEDITED) && !sameEdit(before, UNEDITED)) return m.history_reset()
  const geometry = geometryWords(before, after, size)
  if (typeof name === 'string') return joined([m.history_preset({ name }), ...geometry])
  const phrases = [...geometry, ...colourWords(before.adjustments, after.adjustments)]
  const back = phrases.length > 1 ? earlier.findLast(({ edit }) => sameEdit(edit, after)) : undefined
  return back ? m.history_back({ date: formatDateTime(back.createdAt) }) : joined(phrases)
}

/** One state of a photo in its history. */
export interface HistoryStep {
  title: string
  edit: PhotoEdit
}

export interface HistoryVersion extends HistoryStep {
  entry: EditHistoryEntry
  /** What it went through before it was saved, unless that was a single step. */
  steps: HistoryStep[]
}

function titleOf(
  { action, name, edit }: EditHistoryEntry,
  before: PhotoEdit,
  size: Size,
  earlier: readonly Version[],
): string {
  if (action === 'copied') return m.history_copied()
  if (action === 'reset') return m.history_reset()
  if (action === 'undone') return m.history_undone()
  if (action === 'takenOver') return m.history_taken_over()
  return changeWords(before, edit ?? UNEDITED, size, name, action === 'edited' ? earlier : [])
}

/** The saved versions of a photo in words, in the order they came. */
export function versionsOf(entries: readonly EditHistoryEntry[], size: Size): HistoryVersion[] {
  const versions: HistoryVersion[] = []
  const earlier: Version[] = []
  let before = UNEDITED
  for (const entry of entries) {
    const edit = entry.edit ?? UNEDITED
    versions.push({ entry, edit, title: titleOf(entry, before, size, earlier), steps: stepsOf(entry, before, size) })
    earlier.push({ edit, createdAt: entry.createdAt })
    before = edit
  }
  return versions
}

function stepsOf({ steps }: EditHistoryEntry, start: PhotoEdit, size: Size): HistoryStep[] {
  if (steps.length < 2) return []
  let before = start
  return steps.map(({ edit, name }) => {
    const title = changeWords(before, edit, size, name)
    before = edit
    return { title, edit }
  })
}
