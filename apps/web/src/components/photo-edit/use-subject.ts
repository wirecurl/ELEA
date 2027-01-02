import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useEffect, useEffectEvent, useRef, useState } from 'react'

import { isApiError, isTransient } from '@/lib/api/client'
import { findPersons, findSubjectMap, serverInfoQuery } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { MaskSubject, PhotoPerson, SubjectKind } from '@/lib/api/schema.gen'
import { fullWords, MASK_NAMES, SUBJECT_MASKS } from '@/lib/mask-names'
import { type Joining, MAX_SUBJECTS, sameSubject, subjectOfKind, subjectsOf } from '@/lib/masks'
import { m } from '@/paraglide/messages'

import { watchHands } from './hands'
import type { MaskTool } from './use-masks'

/** What can be asked for as a mask. Everyone together is only offered with what improves them. */
export type SoughtKind = Exclude<SubjectKind, 'everyone'>

/** What is to be found, and what it is to become. */
interface Wanted {
  kind: SoughtKind
  isBackground: boolean
  /** For a further shape of the mask that was chosen, else for a mask. */
  joining?: Joining
}

/** A subject that is looked for, and among how many masks which one was chosen then. */
interface Search extends Wanted {
  assetId: string
  chosen: number
  count: number
}

/** The persons of a photo, one of whom is to be chosen. */
export interface Choice {
  of: Search
  persons: readonly PhotoPerson[]
}

/** Why there is none, and what to look for again where that may help. */
export interface SubjectNotice {
  words: string
  again?: Search
}

/** What the server refuses for now: `not_ready` is a photo it has yet to look at. */
const PASSING = ['model_not_ready', 'too_many_subjects', 'not_ready']
/** Trying again right away would not change that. */
const LASTING = ['not_enough_memory']
/** What the server finds no longer. */
const GONE = ['subjects_disabled', 'model_not_ready']
/** What is said of the subject elsewhere. */
const ERRORS: Partial<Record<SoughtKind, Record<string, () => string>>> = {
  sky: {
    subjects_disabled: m.error_sky_disabled,
    model_not_ready: m.error_sky_not_ready,
    too_many_subjects: m.error_too_many_skies,
    not_enough_memory: m.error_sky_memory,
    subject_failed: m.error_sky_failed,
  },
  person: {
    subjects_disabled: m.error_persons_disabled,
    model_not_ready: m.error_persons_not_ready,
    too_many_subjects: m.error_too_many_persons,
    not_enough_memory: m.error_persons_memory,
    subject_failed: m.error_persons_failed,
  },
}
export const SEARCHING: Record<SoughtKind, () => string> = {
  subject: m.edit_subject_searching,
  sky: m.edit_sky_searching,
  person: m.edit_persons_searching,
}
export const NONE: Record<SoughtKind, () => string> = {
  subject: m.edit_subject_none,
  sky: m.edit_sky_none,
  person: m.edit_persons_none,
}

const isOneOf = (error: unknown, codes: string[]) => codes.some((code) => isApiError(error, code))

/** Why a search came to nothing, and whether another one may not. */
export function problemOf(error: unknown, kind: SoughtKind): { words: string; mayPass: boolean } {
  const own = isApiError(error) ? ERRORS[kind]?.[error.code] : undefined
  const mayPass = isOneOf(error, PASSING) || (isTransient(error) && !isOneOf(error, LASTING))
  return { words: own?.() ?? errorMessage(error), mayPass }
}

/** Whether what the server is known to find has changed. */
export const isGone = (error: unknown): boolean => isOneOf(error, GONE)

/**
 * Finds the subject of a photo, its sky or one of its persons and makes it a mask, or a further shape of the chosen
 * one. `sky` is that of the photo if it was found already.
 */
export function useSubject(assetId: string, tool: MaskTool, sky: MaskSubject | undefined) {
  const queryClient = useQueryClient()
  const { mutateAsync: find } = useMutation({
    mutationFn: async ({ kind, signal }: { kind: SoughtKind; signal: AbortSignal }) =>
      kind === 'person'
        ? (await findPersons(assetId, signal)).persons
        : (await findSubjectMap(assetId, kind, signal)).map,
  })
  const [held, setSearch] = useState<Search>()
  const [heldChoice, setChoice] = useState<Choice>()
  const [heldNotice, setNotice] = useState<SubjectNotice>()
  const [added, setAdded] = useState<string>()
  /** Whether the photo or the mask is no longer the one it was for. */
  const isLost = (of: Search | undefined) =>
    of !== undefined &&
    (of.assetId !== assetId ||
      (of.joining !== undefined && (of.chosen !== tool.chosen || of.count !== tool.masks.length)))
  if (isLost(held)) setSearch(undefined)
  const search = isLost(held) ? undefined : held
  if (isLost(heldChoice?.of)) setChoice(undefined)
  const choice = isLost(heldChoice?.of) ? undefined : heldChoice
  if (isLost(heldNotice?.again)) setNotice(undefined)
  const notice = isLost(heldNotice?.again) ? undefined : heldNotice

  const whenLetGo = useRef<(then: () => void) => void>(undefined)
  // Before a search ends: a slider may be held since then.
  useEffect(() => {
    const ending = new AbortController()
    whenLetGo.current = watchHands(ending.signal, { fields: true })
    return () => ending.abort()
  }, [])

  const hush = () => {
    setNotice(undefined)
    setAdded(undefined)
  }
  /** The only subject a further shape of the chosen mask can be of, if it has one. */
  const ownOf = (joins: boolean): MaskSubject | undefined =>
    joins && tool.mask ? subjectsOf([tool.mask])[0] : undefined
  const isOf = (subject: MaskSubject, kind: SubjectKind) => (subject.kind ?? 'subject') === kind
  /** What was found for one mask is that of the others, too. */
  const knownFor = ({ kind, joining }: Wanted): MaskSubject | undefined => {
    // Which one is for the user to say.
    if (kind === 'person') return undefined
    const own = ownOf(joining !== undefined)
    return own && isOf(own, kind) ? own : (subjectOfKind(tool.masks, kind) ?? (kind === 'sky' ? sky : undefined))
  }
  const subjects = subjectsOf(tool.masks)
  const isFull = subjects.length >= MAX_SUBJECTS
  /** Why no mask can be of this kind, or no further shape of the chosen one. */
  const blocked = (kind: SoughtKind, joins: boolean): string | undefined => {
    const own = ownOf(joins)
    // A further shape of the same person would do nothing, and one of another cannot be.
    if (own) return kind !== 'person' && isOf(own, kind) ? undefined : m.edit_subject_other()
    return isFull && !subjects.some((subject) => isOf(subject, kind)) ? m.edit_subjects_most() : undefined
  }
  const hasRoomFor = (subject: MaskSubject) => !isFull || subjects.some((other) => sameSubject(other, subject))
  const add = (subject: MaskSubject, { kind, isBackground, joining }: Wanted) => {
    const full = tool.full[joining ? 'shape' : 'mask']
    const words = full
      ? fullWords(full)
      : (blocked(kind, joining !== undefined) ?? (hasRoomFor(subject) ? undefined : m.edit_subjects_most()))
    if (words !== undefined) return setNotice({ words })
    tool.addSubject(subject, isBackground, joining)
    setAdded(m.history_mask_added({ name: MASK_NAMES[SUBJECT_MASKS[kind][isBackground ? 1 : 0]]() }))
  }
  const end = useEffectEvent((wanted: Search, found: string | null | readonly PhotoPerson[]) => {
    setSearch(undefined)
    const { kind } = wanted
    if (found === null || found.length === 0) setNotice({ words: NONE[kind]() })
    else if (typeof found === 'string')
      add(knownFor(wanted) ?? (kind === 'subject' ? { map: found } : { map: found, kind }), wanted)
    else if (found.length === 1) setNotice({ words: m.edit_persons_one() })
    else setChoice({ of: wanted, persons: found })
  })
  const fail = useEffectEvent((wanted: Search, error: unknown) => {
    setSearch(undefined)
    const { words, mayPass } = problemOf(error, wanted.kind)
    setNotice({ words, again: mayPass ? wanted : undefined })
    if (isGone(error)) void queryClient.invalidateQueries({ queryKey: serverInfoQuery.queryKey })
  })
  useEffect(() => {
    if (!search) return
    const ending = new AbortController()
    find({ kind: search.kind, signal: ending.signal }).then(
      // What is dragged or written must not become that of another mask.
      (found) => !ending.signal.aborted && whenLetGo.current?.(() => !ending.signal.aborted && end(search, found)),
      (error: unknown) => !ending.signal.aborted && fail(search, error),
    )
    return () => ending.abort()
  }, [search, find])

  return {
    search,
    /** Those of whom one is to be chosen. */
    choice,
    notice,
    /** What was added last, for those who do not see it. */
    added,
    add: (wanted: Wanted) => {
      hush()
      setChoice(undefined)
      const known = knownFor(wanted)
      if (known) add(known, wanted)
      else setSearch({ ...wanted, assetId, chosen: tool.chosen, count: tool.masks.length })
    },
    blocked,
    /** Whether the masks of the photo can be of this person, too. */
    canChoose: ({ map }: PhotoPerson) => hasRoomFor({ map, kind: 'person' }),
    choose: ({ map }: PhotoPerson) => {
      if (!choice) return
      setChoice(undefined)
      add({ map, kind: 'person' }, choice.of)
    },
    hush,
    /** Gives up what is looked for or to be chosen. Whether there was something. */
    drop: (): boolean => {
      hush()
      setSearch(undefined)
      setChoice(undefined)
      return search !== undefined || choice !== undefined
    },
    /** Gives up who is looked for or to be chosen, which only the masks show. */
    dropPersons: () => {
      if (search?.kind === 'person') setSearch(undefined)
      setChoice(undefined)
    },
  }
}

export type SubjectTool = ReturnType<typeof useSubject>
