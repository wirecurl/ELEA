import type { Asset, EditStyle, PhotoVersion } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

import { sameStyle, styleIn } from './edit-style'
import { nameError } from './names'
import { type EditState, sameEdit, UNEDITED } from './photo-edit'
import { styleName } from './presets'

/** From which `editing` of its server on states of a photo are kept under names. */
export const VERSIONS_SINCE = 9
/** The most the server keeps of a photo. */
export const MAX_VERSIONS = 20
/** The most characters of a name, counted as the server does. */
export const VERSION_NAME_MAX = 80

/** Whether two states are the same to the server, which knows a look without a style beside it, too. */
export const isSameVersion = (a: EditState, b: EditState): boolean =>
  sameEdit(a.edit, b.edit) &&
  (sameEdit(a.edit, UNEDITED) || sameStyle(styleIn(a.edit.adjustments, a.style), styleIn(b.edit.adjustments, b.style)))

/** The version a state of the photo is, if it is kept as one. */
export const versionOf = (versions: readonly PhotoVersion[], state: EditState): PhotoVersion | undefined =>
  versions.find((version) => isSameVersion(version, state))

export interface ShownState extends EditState {
  /** The same for as long as the state is. */
  key: string
  /** Its name, if it is a version. */
  name?: string
  /** Whether it is what the photo shows everywhere. */
  isCurrent: boolean
  isOriginal: boolean
}

/**
 * What the photo can show: its versions in the order they came, after what it shows now if that is none of them, and
 * last the original.
 */
export function statesOf({ edit, versions = [] }: Pick<Asset, 'edit' | 'versions'>): ShownState[] {
  const now: EditState = { edit: edit?.settings ?? UNEDITED, style: edit?.style }
  const told = (state: EditState & { name?: string }, isOriginal = false): ShownState => ({
    edit: state.edit,
    style: state.style,
    name: state.name,
    key: JSON.stringify([state.edit, state.style]),
    isCurrent: isSameVersion(state, now),
    isOriginal,
  })
  const kept = versions.map((version) => told(version))
  const original = told({ edit: UNEDITED }, true)
  const isListed = original.isCurrent || kept.some(({ isCurrent }) => isCurrent)
  return [...(isListed ? [] : [told(now)]), ...kept, original]
}

/** What a state of the photo is called where it is shown. */
export const stateName = ({ name, isOriginal }: ShownState): string =>
  name ?? (isOriginal ? m.history_original() : m.versions_now())

/** Whether a state that is about to be replaced has to be given a name to be kept as a version. */
export const needsName = (before: EditState, after: EditState, versions: readonly PhotoVersion[]): boolean =>
  !sameEdit(before.edit, UNEDITED) && !isSameVersion(before, after) && versionOf(versions, before) === undefined

/** "Version 1" or the first after it that is not taken. */
export function freeName(taken: readonly string[]): string {
  let number = 1
  while (taken.includes(m.version_numbered({ number: number.toString() }))) number += 1
  return m.version_numbered({ number: number.toString() })
}

/** A name to begin with: that of the look, unless a version has it. */
export function suggestedName(style: EditStyle | null | undefined, taken: readonly string[]): string {
  const name = style ? styleName(style) : undefined
  return name === undefined || taken.includes(name) || versionNameError(name) !== undefined ? freeName(taken) : name
}

/** What is wrong with the name of a version, if anything. */
export const versionNameError = (name: string): string | undefined =>
  nameError(name, VERSION_NAME_MAX) ?? (/\p{Cc}/u.test(name.trim()) ? m.version_name_characters() : undefined)

/** The same for a state that has none of the names that are `taken` yet; it may take one, but not be one too many. */
export const newVersionNameError = (name: string, taken: readonly string[]): string | undefined =>
  versionNameError(name) ??
  (taken.length >= MAX_VERSIONS && !taken.includes(name.trim()) ? m.error_too_many_versions() : undefined)
