import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useEffect, useEffectEvent, useRef, useState } from 'react'

import { isApiError, isTransient } from '@/lib/api/client'
import { findSubjectMap, serverInfoQuery } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import { fullWords, MASK_NAMES } from '@/lib/mask-names'
import { type Joining, mainSubject, MAX_SUBJECTS, sameSubject, subjectsOf } from '@/lib/masks'
import { m } from '@/paraglide/messages'

import { watchHands } from './hands'
import type { MaskTool } from './use-masks'

/** What a found subject is to become. */
interface Wanted {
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

function noticeOf(error: unknown, wanted: Search): SubjectNotice {
  const isOneOf = (codes: string[]) => codes.some((code) => isApiError(error, code))
  const mayPass = isOneOf(PASSING) || (isTransient(error) && !isOneOf(LASTING))
  return { words: errorMessage(error), again: mayPass ? wanted : undefined }
}

/** Finds the subject of a photo and makes it a mask, or a further shape of the chosen one. */
export function useSubject(assetId: string, tool: MaskTool) {
  const queryClient = useQueryClient()
  const { mutateAsync: find } = useMutation({ mutationFn: (signal: AbortSignal) => findSubjectMap(assetId, signal) })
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
  // What was found for one mask is that of the others, too.
  const main = mainSubject(tool.masks)
  const known = main?.map
  const add = (map: string, { isBackground, joining }: Wanted) => {
    const full = tool.full[joining ? 'shape' : 'mask']
    if (full) return setNotice({ words: fullWords(full) })
    tool.addSubject(map, isBackground, joining)
    setAdded(m.history_mask_added({ name: MASK_NAMES[isBackground ? 'background' : 'subject']() }))
  }
  const end = useEffectEvent((wanted: Search, map: string | null) => {
    setSearch(undefined)
    if (map === null) setNotice({ words: m.edit_subject_none() })
    else add(known ?? map, wanted)
  })
  const fail = useEffectEvent((wanted: Search, error: unknown) => {
    setSearch(undefined)
    setNotice(noticeOf(error, wanted))
    // It was turned off since the editor asked.
    if (isApiError(error, 'subjects_disabled'))
      void queryClient.invalidateQueries({ queryKey: serverInfoQuery.queryKey })
  })
  useEffect(() => {
    if (!search) return
    const ending = new AbortController()
    find(ending.signal).then(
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
      if (known) add(known, wanted)
      else setSearch({ ...wanted, assetId, chosen: tool.chosen, count: tool.masks.length })
    },
    /** Whether there may be a mask of the subject, or a shape of it in the chosen mask, which is of no other then. */
    fits: (joins: boolean): boolean => {
      const [own] = joins && tool.mask ? subjectsOf([tool.mask]) : []
      if (own) return main !== undefined && sameSubject(own, main)
      return main !== undefined || subjectsOf(tool.masks).length < MAX_SUBJECTS
    },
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
