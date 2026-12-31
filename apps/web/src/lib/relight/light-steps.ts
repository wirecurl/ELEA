import { asksForLight, carried, RAW_PROCESS } from '@/lib/base'
import { changed, current, type Session } from '@/lib/edit-steps'
import type { EditState } from '@/lib/photo-edit'

/** Whether the state shown asks for other light only since it was opened, or since a state was restored. */
function isNew({ steps, at }: Session): boolean {
  for (let step = at; step > 0 && !steps[step].isRestored; step = steps[step].before) {
    if (!asksForLight(steps[steps[step].before].draft)) return true
  }
  return false
}

/**
 * The session once the light of the sensor is there: what was set while it was not looks the same with it, as one more
 * step. An edit from before stays with the picture.
 */
export function withLight(session: Session): Session {
  const { draft } = current(session)
  if (draft.raw || !asksForLight(draft) || !isNew(session)) return session
  return changed(session, { draft: carried(draft, RAW_PROCESS) }, 0)
}

/** A state that looks the same but starts from the picture. */
export function onPicture({ edit, style }: EditState): EditState {
  const { style: carriedStyle, ...rest } = carried({ ...edit, style }, undefined)
  return { edit: rest, style: carriedStyle }
}

/** The session where no edit can start from the light: each of its states looks the same with the picture. */
export const withoutLight = (session: Session): Session =>
  session.steps.some(({ draft }) => draft.raw)
    ? { ...session, steps: session.steps.map((step) => ({ ...step, draft: carried(step.draft, undefined) })) }
    : session
