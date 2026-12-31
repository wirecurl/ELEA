import type { EditStep } from '@/lib/api/schema.gen'

import { sameStyle } from './edit-style'
import { type Draft, type EditState, sameState, type Size, stateOf } from './photo-edit'

/** A state of the photo, or of what else is edited, in its editor. */
export interface Step<D = Draft> {
  draft: D
  /** What was changed: one change after the other of the same thing is one step. */
  subject?: string
  /** The step an undo leads to. */
  before: number
  /** Set when the draft was saved before instead of made here. */
  isRestored?: boolean
}

/**
 * All steps since it was opened in the editor, the first of them as it was saved. Going back only moves `at`:
 * nothing is ever taken out, so everything that was seen can be seen again.
 */
export interface Session<D = Draft> {
  steps: readonly Step<D>[]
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

export const begin = <D>(draft: D): Session<D> => ({ steps: [{ draft, before: 0 }], at: 0, ahead: [], joins: 0 })

export const current = <D>({ steps, at }: Session<D>): Step<D> => steps[at] ?? steps[0]

export type Change<D = Draft> = Omit<Step<D>, 'before'>

const isJoined = <D>(session: Session<D>, subject: string | undefined, now: number) =>
  subject !== undefined &&
  session.at === session.steps.length - 1 &&
  session.at > 0 &&
  current(session).subject === subject &&
  now < session.joins

/** The state before the step that a change of `subject` makes, or belongs to. */
export const baseOf = <D>(session: Session<D>, subject: string | undefined, now: number): D => {
  const { draft, before } = current(session)
  return isJoined(session, subject, now) ? session.steps[before].draft : draft
}

/** The session with a new state at its end. */
export function changed<D>(session: Session<D>, change: Change<D>, now: number): Session<D> {
  const { steps, at } = session
  const last = steps.length - 1
  if (isJoined(session, change.subject, now)) {
    const step = { ...change, before: current(session).before }
    return { ...session, steps: [...steps.slice(0, last), step], joins: Infinity }
  }
  const { draft, before } = current(session)
  // After going back, the state gone back to follows the ones left behind, so that the steps read in order.
  const back = at === last ? steps : [...steps, { draft, before }]
  return {
    steps: [...back, { ...change, before: back.length - 1 }],
    at: back.length,
    ahead: [],
    joins: change.subject === undefined ? 0 : Infinity,
  }
}

/** The end of a drag or of a key press. */
export const settled = <D>(session: Session<D>, now: number): Session<D> =>
  session.joins === Infinity ? { ...session, joins: now + PAUSE_MS } : session

export const canUndo = ({ at }: Pick<Session, 'at'>): boolean => at > 0
export const canRedo = ({ ahead }: Pick<Session, 'ahead'>): boolean => ahead.length > 0

export const undone = <D>(session: Session<D>): Session<D> =>
  canUndo(session)
    ? { ...session, at: current(session).before, ahead: [...session.ahead, session.at], joins: 0 }
    : session

export function redone<D>(session: Session<D>): Session<D> {
  const next = session.ahead.at(-1)
  return next === undefined ? session : { ...session, at: next, ahead: session.ahead.slice(0, -1), joins: 0 }
}

/** Goes to any step; an undo leads on from there. */
export const wentTo = (session: Session, at: number): Session =>
  at === session.at ? session : { ...session, at, ahead: [], joins: 0 }

/** What to save: the state shown, and how it came to be. */
export function saved(session: Session, size: Size): EditState & { steps: EditStep[] } {
  const shown = stateOf(current(session).draft, size)
  const [start, ...steps] = session.steps.map(({ draft }) => stateOf(draft, size))
  if (session.at !== session.steps.length - 1) steps.push(shown)
  const told = steps.filter((step, index) => index === 0 || !sameState(step, steps[index - 1]))
  const states = [...told.slice(0, -1), shown]
  const named = states.map((state, index): EditStep => {
    const before = index === 0 ? start : states[index - 1]
    // Of a preset only the step that laid it on or changed its strength is one of it.
    const laid = state.style && !sameStyle(before.style ?? undefined, state.style)
    return { ...state, name: laid ? state.style?.name : undefined }
  })
  return { ...shown, steps: thinned(named) }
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
