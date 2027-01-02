import { m } from '@/paraglide/messages'

import { type Improvement, type NoRoom, type Unsuited } from './improvements'
import { fullWords } from './mask-names'

export const IMPROVEMENT_NAMES: Record<Improvement, () => string> = {
  bluer: m.edit_improve_bluer,
  dramatic: m.edit_improve_dramatic,
  evening: m.edit_improve_evening,
  brighter: m.edit_improve_brighter,
  standOut: m.edit_improve_stand_out,
  greyAround: m.edit_improve_grey_around,
}

/** Why one is not offered for a photo, or none of them where that is the same for all. */
export const UNSUITED: Record<Unsuited, () => string> = {
  white: m.edit_improve_white,
  dark: m.edit_improve_dark,
  glowing: m.edit_improve_glowing,
  noBlue: m.edit_improve_no_blue,
  noClouds: m.edit_improve_no_clouds,
  onlyBlue: m.edit_improve_only_blue,
  greenish: m.edit_improve_greenish,
  alone: m.edit_improve_alone,
  colourless: m.edit_improve_colourless,
}

export const noRoomWords = (full: NoRoom): string => (full === 'subjects' ? m.edit_subjects_most() : fullWords(full))

/** What is improved beside the sky: the persons of a photo, or what it is of when there are none. */
export const somebodyName = (isOfSubject: boolean): string =>
  isOfSubject ? m.edit_improve_subject() : m.edit_improve_persons()
