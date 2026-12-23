import type { Adjustments, EditStep, PhotoEdit } from '@/lib/api/schema.gen'

import { type Draft, sameEdit, settingsOf, type Size } from './photo-edit'

/** A look or preset laid over what a photo had, while its strength can still be changed. */
export interface AppliedStyle {
  /** Missing when it is none that is offered, as the look of a preset that was deleted. */
  id?: string
  /** The name of a preset. */
  name?: string
  settings: Adjustments
  strength: number
  over: Adjustments
}

/** A state of the photo in the editor. */
export interface Step {
  draft: Draft
  /** The look or preset it applied, if it did. */
  applied?: AppliedStyle
  /** What was changed: one change after the other of the same thing is one step. */
  subject?: string
  /** The step an undo leads to. */
  before: number
}

/**
 * All steps since the photo was opened in the editor, the first of them as it was saved. Going back only moves `at`:
 * nothing is ever taken out, so everything that was seen can be seen again.
 */
export interface Session {
  steps: readonly Step[]
  at: number
  /** The steps a redo leads to, the next one last. */
  ahead: readonly number[]
  /** Until when a change of the same thing still belongs to the last step; without end while it is being dragged. */
  joins: number
}

/** Pauses this short between two changes of the same thing, as with an arrow key, do not make two steps. */
const PAUSE_MS = 1000

/** The most steps the server takes with one edit, and the most bytes of them that surely fit into a request. */
export const MAX_STEPS = 200
const MAX_BYTES = 800_000

export const begin = (draft: Draft): Session => ({ steps: [{ draft, before: 0 }], at: 0, ahead: [], joins: 0 })

export const current = ({ steps, at }: Session): Step => steps[at] ?? steps[0]

export interface Change {
  draft: Draft
  applied?: AppliedStyle
  subject?: string
}

/** The session with a new state at its end. */
export function changed(session: Session, change: Change, now: number): Session {
  const { steps, at, joins } = session
  const last = steps.length - 1
  const joined = change.subject !== undefined && at === last && at > 0 && current(session).subject === change.subject
  if (joined && now < joins) {
    const step = { ...change, before: current(session).before }
    return { ...session, steps: [...steps.slice(0, last), step], joins: Infinity }
  }
  const { draft, applied, before } = current(session)
  // After going back, the state gone back to follows the ones left behind, so that the steps read in order.
  const back = at === last ? steps : [...steps, { draft, applied, before }]
  return {
    steps: [...back, { ...change, before: back.length - 1 }],
    at: back.length,
    ahead: [],
    joins: change.subject === undefined ? 0 : Infinity,
  }
}

/** The end of a drag or of a key press. */
export const settled = (session: Session, now: number): Session =>
  session.joins === Infinity ? { ...session, joins: now + PAUSE_MS } : session

export const canUndo = ({ at }: Session): boolean => at > 0
export const canRedo = ({ ahead }: Session): boolean => ahead.length > 0

export const undone = (session: Session): Session =>
  canUndo(session)
    ? { ...session, at: current(session).before, ahead: [...session.ahead, session.at], joins: 0 }
    : session

export function redone(session: Session): Session {
  const next = session.ahead.at(-1)
  return next === undefined ? session : { ...session, at: next, ahead: session.ahead.slice(0, -1), joins: 0 }
}

/** Goes to any step; an undo leads on from there. */
export const wentTo = (session: Session, at: number): Session =>
  at === session.at ? session : { ...session, at, ahead: [], joins: 0 }

/** What to save: the state shown, and how it came to be. */
export function saved(session: Session, size: Size): { edit: PhotoEdit; steps: EditStep[] } {
  const stepOf = ({ draft, applied }: Step): EditStep => ({ edit: settingsOf(draft, size), name: applied?.name })
  const shown = stepOf(current(session))
  const steps = session.steps.slice(1).map(stepOf)
  if (session.at !== session.steps.length - 1) steps.push(shown)
  const told = steps.filter(({ edit }, index) => index === 0 || !sameEdit(edit, steps[index - 1].edit))
  return { edit: shown.edit, steps: thinned([...told.slice(0, -1), { ...shown, name: told.at(-1)?.name }]) }
}

/** Evenly fewer steps, the last always among them. */
function thinned(steps: EditStep[]): EditStep[] {
  let most = Math.min(steps.length, MAX_STEPS)
  for (;;) {
    const kept = Array.from({ length: most }, (_, index) => steps[steps.length - 1 - spread(index, most, steps.length)])
    if (most === 1 || JSON.stringify(kept).length <= MAX_BYTES) return kept.toReversed()
    most = Math.ceil(most / 2)
  }
}

const spread = (index: number, count: number, of: number) =>
  count === 1 ? 0 : Math.round((index * (of - 1)) / (count - 1))
