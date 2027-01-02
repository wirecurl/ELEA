import { m } from '@/paraglide/messages'

import { type Improvement, type NoRoom, type Unsuited } from './improvements'
import { fullWords } from './mask-names'

export const IMPROVEMENT_NAMES: Record<Improvement, () => string> = {
  bluer: m.edit_improve_bluer,
  dramatic: m.edit_improve_dramatic,
  evening: m.edit_improve_evening,
}

/** Why one is not offered for a sky, or none of them where that is the same for all. */
export const UNSUITED: Record<Unsuited, () => string> = {
  white: m.edit_improve_white,
  dark: m.edit_improve_dark,
  glowing: m.edit_improve_glowing,
  noBlue: m.edit_improve_no_blue,
  noClouds: m.edit_improve_no_clouds,
  onlyBlue: m.edit_improve_only_blue,
  greenish: m.edit_improve_greenish,
}

export const noRoomWords = (full: NoRoom): string => (full === 'subjects' ? m.edit_subjects_most() : fullWords(full))
