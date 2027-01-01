import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useEffect, useEffectEvent, useRef, useState } from 'react'

import { isApiError, isTransient } from '@/lib/api/client'
import { findSubjectMap, serverInfoQuery } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { MaskSubject, SubjectKind } from '@/lib/api/schema.gen'
import { fullWords, MASK_NAMES, SUBJECT_MASKS } from '@/lib/mask-names'
import { type Joining, MAX_SUBJECTS, subjectOfKind, subjectsOf } from '@/lib/masks'
import { m } from '@/paraglide/messages'

import { watchHands } from './hands'
import type { MaskTool } from './use-masks'

/** What is to be found, and what it is to become. */
interface Wanted {
  kind: SubjectKind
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
const SKY_ERRORS: Record<string, () => string> = {
  subjects_disabled: m.error_sky_disabled,
  model_not_ready: m.error_sky_not_ready,
  too_many_subjects: m.error_too_many_skies,
  not_enough_memory: m.error_sky_memory,
  subject_failed: m.error_sky_failed,
}

function noticeOf(error: unknown, wanted: Search): SubjectNotice {
  const isOneOf = (codes: string[]) => codes.some((code) => isApiError(error, code))
  const mayPass = isOneOf(PASSING) || (isTransient(error) && !isOneOf(LASTING))
  const ofSky = wanted.kind === 'sky' && isApiError(error) ? SKY_ERRORS[error.code] : undefined
  return { words: ofSky?.() ?? errorMessage(error), again: mayPass ? wanted : undefined }
}

/** Finds the subject of a photo or its sky and makes it a mask, or a further shape of the chosen one. */
export function useSubject(assetId: string, tool: MaskTool) {
  const queryClient = useQueryClient()
  const { mutateAsync: find } = useMutation({
    mutationFn: ({ kind, signal }: { kind: SubjectKind; signal: AbortSignal }) => findSubjectMap(assetId, kind, signal),
  })
  const [held, setSearch] = useState<Search>()
  const [heldNotice, setNotice] = useState<SubjectNotice>()
  const [added, setAdded] = useState<string>()
  /** Whether the photo or the mask is no longer the one it was for. */
  const isLost = (of: Search | undefined) =>
    of !== undefined &&
    (of.assetId !== assetId ||
      (of.joining !== undefined && (of.chosen !== tool.chosen || of.count !== tool.masks.length)))
  if (isLost(held)) setSearch(undefined)
  const search = isLost(held) ? undefined : held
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
    const own = ownOf(joining !== undefined)
    return own && isOf(own, kind) ? own : subjectOfKind(tool.masks, kind)
  }
  /** Why no mask can be of this kind, or no further shape of the chosen one. */
  const blocked = (kind: SubjectKind, joins: boolean): string | undefined => {
    const own = ownOf(joins)
    if (own) return isOf(own, kind) ? undefined : m.edit_subject_other()
    const isFull = !subjectOfKind(tool.masks, kind) && subjectsOf(tool.masks).length >= MAX_SUBJECTS
    return isFull ? m.edit_subjects_most() : undefined
  }
  const add = (subject: MaskSubject, { kind, isBackground, joining }: Wanted) => {
    const full = tool.full[joining ? 'shape' : 'mask']
    const words = full ? fullWords(full) : blocked(kind, joining !== undefined)
    if (words !== undefined) return setNotice({ words })
    tool.addSubject(subject, isBackground, joining)
    setAdded(m.history_mask_added({ name: MASK_NAMES[SUBJECT_MASKS[kind][isBackground ? 1 : 0]]() }))
  }
  const end = useEffectEvent((wanted: Search, map: string | null) => {
    setSearch(undefined)
    const { kind } = wanted
    if (map === null) setNotice({ words: kind === 'sky' ? m.edit_sky_none() : m.edit_subject_none() })
    else add(knownFor(wanted) ?? (kind === 'sky' ? { map, kind } : { map }), wanted)
  })
  const fail = useEffectEvent((wanted: Search, error: unknown) => {
    setSearch(undefined)
    setNotice(noticeOf(error, wanted))
    if (GONE.some((code) => isApiError(error, code)))
      void queryClient.invalidateQueries({ queryKey: serverInfoQuery.queryKey })
  })
  useEffect(() => {
    if (!search) return
    const ending = new AbortController()
    find({ kind: search.kind, signal: ending.signal }).then(
      // What is dragged or written must not become that of another mask.
      ({ map }) => !ending.signal.aborted && whenLetGo.current?.(() => !ending.signal.aborted && end(search, map)),
      (error: unknown) => !ending.signal.aborted && fail(search, error),
    )
    return () => ending.abort()
  }, [search, find])

  return {
    search,
    notice,
    /** What was added last, for those who do not see it. */
    added,
    add: (wanted: Wanted) => {
      hush()
      const known = knownFor(wanted)
      if (known) add(known, wanted)
      else setSearch({ ...wanted, assetId, chosen: tool.chosen, count: tool.masks.length })
    },
    blocked,
    hush,
    /** Gives up what is looked for. Whether there was something. */
    drop: (): boolean => {
      hush()
      setSearch(undefined)
      return search !== undefined
    },
  }
}

export type SubjectTool = ReturnType<typeof useSubject>
