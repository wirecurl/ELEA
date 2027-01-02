import { useState } from 'react'

import { findPersons, findSubjectMap } from '@/lib/api/endpoints'
import type { Mask, MaskSubject, PhotoEdit, PhotoPerson } from '@/lib/api/schema.gen'
import { noRoomWords } from '@/lib/improvement-words'
import { improvementIn } from '@/lib/improvements'
import { MAX_SUBJECTS, sameSubject, subjectOfKind, subjectsOf } from '@/lib/masks'

import type { PreviewSource } from './use-preview-source'
import { none, type Sought, unanswered, useSearch, useStarts } from './use-sought'

/** Who can be improved: all persons of a photo, or one of them. */
export interface Somebody {
  subject: MaskSubject
  /** Of a single one. */
  person?: PhotoPerson
  isFree: boolean
}

const isAnybody = ({ kind }: MaskSubject) => kind === 'person' || kind === 'everyone'

/**
 * Looks for the persons of a photo once nothing else is looked for, for as long as the editor is open. In a photo without
 * any it is the subject that can be improved, which takes the server long and is looked for only when somebody asks.
 */
export function useSomebody({
  masks,
  raw,
  isOn,
  findsSubjects,
  hasEveryone,
  isHeld,
  ...photo
}: {
  assetId: string
  /** Tells the files of a photo apart. */
  version: string | undefined
  source: PreviewSource | undefined
  masks: readonly Mask[]
  raw: PhotoEdit['raw']
  /** Whether the server looks for persons. */
  isOn: boolean
  /** Whether it looks for the subject of a photo without any. */
  findsSubjects: boolean
  /** Whether it draws masks of all of them together. */
  hasEveryone: boolean
  /** Whether another search comes first. */
  isHeld: boolean
}) {
  const { assetId, version, source } = photo
  const isReady = source !== undefined && version !== undefined
  const [askedFor, setAskedFor] = useState<string>()
  const isAsked = askedFor === assetId
  // Whom the user chose last, or whom an improvement is of: when it goes, the next one is for the same.
  const [held, setHeld] = useState<{ assetId: string; subject: MaskSubject }>()
  const laid = improvementIn(masks, 'subject', raw)
  const kept = held?.assetId === assetId ? held.subject : undefined
  if (laid && !(kept && sameSubject(kept, laid.subject))) setHeld({ assetId, subject: laid.subject })

  // Another improvement takes the place of the one there is.
  const taken = subjectsOf(masks.filter((_, index) => !laid?.masks.includes(index)))
  const isFull = taken.length >= MAX_SUBJECTS
  const isFree = (subject: MaskSubject) => !isFull || taken.some((other) => sameSubject(other, subject))

  const search = useSearch(
    ['persons', assetId, version],
    (signal) => findPersons(assetId, signal),
    isOn && isReady && (!isHeld || isAsked),
  )
  const all = search.data?.everyone
  const choices: Somebody[] = [
    ...(hasEveryone && all ? [{ subject: { map: all, kind: 'everyone' as const } }] : []),
    ...(search.data?.persons ?? []).map((person) => ({
      subject: { map: person.map, kind: 'person' as const },
      person,
    })),
  ].map((somebody) => ({ ...somebody, isFree: isFree(somebody.subject) }))
  const isNobody = search.data?.persons.length === 0

  const known =
    laid?.subject ??
    (kept && isFree(kept) ? kept : undefined) ??
    choices.find((somebody) => somebody.isFree)?.subject ??
    // Masks that were made by hand tell where somebody is as well.
    (isFull ? taken.find(isAnybody) : undefined) ??
    (isNobody ? subjectOfKind(masks, 'subject') : undefined)
  const subjectSearch = useSearch(
    ['subject', assetId, version],
    async (signal) => (await findSubjectMap(assetId, 'subject', signal)).map,
    findsSubjects && isNobody && isReady && isAsked && !known && !isFull,
  )
  const subject: MaskSubject | undefined = known ?? (subjectSearch.data ? { map: subjectSearch.data } : undefined)
  const reading = useStarts(photo, subject)
  const isOfSubject = subject ? !isAnybody(subject) : isNobody

  const now = (): Sought => {
    const kind = isOfSubject ? 'subject' : 'person'
    if (reading.data) return subject ? { state: 'found', subject, starts: reading.data } : unanswered(reading, kind)
    if (reading.data === null || subjectSearch.data === null) return none(kind)
    if (subject) return unanswered(reading, kind)
    if (!search.data) return unanswered(search, 'person')
    if (isFull) return { state: 'full', words: noRoomWords('subjects') }
    if (!findsSubjects) return none('person')
    return isAsked ? unanswered(subjectSearch, 'subject') : { state: 'unasked' }
  }
  const sought = now()
  return {
    sought,
    /** Who there is to choose from, all of them first. */
    choices,
    /** Who an improvement is for. */
    subject,
    /** Whether it is about what else the photo shows, as nobody is in it. */
    isOfSubject,
    isOffered: isOn || subject !== undefined,
    choose: (somebody: MaskSubject) => setHeld({ assetId, subject: somebody }),
    /** Somebody wants to improve them: looks for what was not yet looked for, and once more for what failed. */
    ask: () => {
      setAskedFor(assetId)
      if (sought.state === 'failed') void (subject ? reading : isNobody ? subjectSearch : search).refetch()
    },
  }
}
