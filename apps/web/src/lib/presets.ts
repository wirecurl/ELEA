import type { Adjustments, Preset, PresetNote, PresetNoteKind } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

import { isOnlyLook, styled, withLook } from './adjustments'
import { BUILT_IN_LOOKS, type BuiltInLook } from './color/looks'
import type { AppliedStyle } from './edit-steps'
import { formatList } from './format'
import { nameError } from './names'

/** Something that can be laid over a photo: a built-in look or a preset of the user. */
export interface Style {
  id: string
  name: string
  settings: Adjustments
  /** The preset behind it. */
  preset?: Preset
}

const LOOK_NAMES: Record<BuiltInLook, () => string> = {
  clear: m.look_clear,
  portrait: m.look_portrait,
  golden: m.look_golden,
  soft: m.look_soft,
  faded: m.look_faded,
  deep: m.look_deep,
  dusk: m.look_dusk,
  nordic: m.look_nordic,
  meadow: m.look_meadow,
  slate: m.look_slate,
  ember: m.look_ember,
  silver: m.look_silver,
  charcoal: m.look_charcoal,
  mist: m.look_mist,
  umber: m.look_umber,
}

const isBuiltIn = (key: string): key is BuiltInLook => Object.hasOwn(LOOK_NAMES, key)

/** What a look of a photo is called: a built-in one in the user's language, an imported one by its title. */
export const lookName = ({ name, lut }: { name: string; lut?: string }): string =>
  lut === undefined && isBuiltIn(name) ? LOOK_NAMES[name]() : name

export const builtInStyles = (): Style[] =>
  [...BUILT_IN_LOOKS.keys()].map((key) => ({
    id: `look:${key}`,
    name: lookName({ name: key }),
    settings: { look: { name: key, strength: 100 } },
  }))

export const styleOf = (preset: Preset): Style => ({
  id: preset.id,
  name: preset.name,
  settings: preset.adjustments,
  preset,
})

const alphabetical = (a: string, b: string) => a.localeCompare(b, getLocale(), { numeric: true })

/** The groups of the presets, by name. */
export const groupsOf = (presets: readonly Preset[]): string[] =>
  [...new Set(presets.flatMap(({ group }) => group ?? []))].toSorted(alphabetical)

/** The presets of a group, or without `group` those in none, by name. */
export const presetsIn = (presets: readonly Preset[], group: string | undefined): Preset[] =>
  presets.filter((preset) => (preset.group ?? undefined) === group).toSorted((a, b) => alphabetical(a.name, b.name))

/** The group of a preset while it is chosen. */
export type GroupChoice = { kind: 'none' } | { kind: 'known'; name: string } | { kind: 'new'; name: string }

export const groupChoice = (group: string | null | undefined): GroupChoice =>
  typeof group === 'string' ? { kind: 'known', name: group } : { kind: 'none' }

export const groupError = (choice: GroupChoice) => (choice.kind === 'new' ? nameError(choice.name) : undefined)

/** The group as it is sent. */
export const chosenGroup = (choice: GroupChoice) => (choice.kind === 'none' ? null : choice.name.trim())

/** The style whose look a photo has, wherever its strength stands. */
export const styleOfLook = (styles: readonly Style[], look: Adjustments['look']): Style | undefined =>
  look &&
  styles.find(
    ({ settings }) =>
      isOnlyLook(settings) &&
      settings.look?.lut === look.lut &&
      (look.lut !== undefined || settings.look?.name === look.name),
  )

/** The style a photo has: the one just laid over it, or else its look, whose strength can always be changed. */
export function appliedTo(
  adjustments: Adjustments,
  applied: AppliedStyle | undefined,
  styles: readonly Style[],
): AppliedStyle | undefined {
  const { look } = adjustments
  if (applied || !look) return applied
  return {
    id: styleOfLook(styles, look)?.id,
    settings: { look: { ...look, strength: 100 } },
    strength: look.strength,
    over: withLook(adjustments, undefined),
  }
}

/** Light and colour with a style over it. */
export const withStyle = (applied: AppliedStyle): Adjustments =>
  styled(applied.settings, applied.strength, applied.over)

const NOTES: Record<PresetNoteKind, (detail: string | undefined) => string> = {
  profile: (detail) =>
    detail === undefined ? m.preset_note_profile_unnamed() : m.preset_note_profile({ detail: detail }),
  lookTable: m.preset_note_look_table,
  oldProcess: m.preset_note_old_process,
  whiteBalance: m.preset_note_white_balance,
  automatic: m.preset_note_automatic,
  masks: m.preset_note_masks,
  pointColor: m.preset_note_point_color,
  calibration: m.preset_note_calibration,
  texture: m.preset_note_texture,
  clarity: m.preset_note_clarity,
  dehaze: m.preset_note_dehaze,
  sharpening: m.preset_note_sharpening,
  noiseReduction: m.preset_note_noise_reduction,
  grain: m.preset_note_grain,
  vignette: m.preset_note_vignette,
  lensCorrection: m.preset_note_lens_correction,
  lensBlur: m.preset_note_lens_blur,
  transform: m.preset_note_transform,
  crop: m.preset_note_crop,
  hdr: m.preset_note_hdr,
  parametricCurve: m.preset_note_parametric_curve,
  other: (detail) => m.preset_note_other({ detail: detail ?? '…' }),
}

/** Drawn, but only close to what the program the file is from would draw. */
const CLOSE: ReadonlySet<PresetNoteKind> = new Set(['parametricCurve'])

/** What notes are about, as a list. */
export const noteNames = (notes: readonly PresetNote[]): string =>
  formatList(notes.map(({ kind, detail }) => NOTES[kind](detail ?? undefined)))

/** What a preset does not do as its file says, in whole sentences. */
export function notesOf(notes: readonly PresetNote[]): string[] {
  const named = (close: boolean) => noteNames(notes.filter(({ kind }) => CLOSE.has(kind) === close))
  const [left, close] = [named(false), named(true)]
  return [...(left ? [m.preset_left_out({ notes: left })] : []), ...(close ? [m.preset_close({ notes: close })] : [])]
}
