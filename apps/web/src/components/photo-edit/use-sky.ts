import { useState } from 'react'

import { findSubjectMap } from '@/lib/api/endpoints'
import type { Mask, MaskSubject } from '@/lib/api/schema.gen'
import { noRoomWords } from '@/lib/improvement-words'
import { MAX_SUBJECTS, subjectOfKind, subjectsOf } from '@/lib/masks'

import type { PreviewSource } from './use-preview-source'
import { none, type Sought, unanswered, useSearch, useStarts } from './use-sought'

/**
 * Looks for the sky of a photo as soon as `source` shows that the photo is there, for as long as the editor is open.
 * `version` tells the files of a photo apart. Masks of the sky tell where it is without a search.
 */
export function useSky({
  masks,
  isOn,
  ...photo
}: {
  assetId: string
  version: string | undefined
  source: PreviewSource | undefined
  masks: readonly Mask[]
  /** Whether the server looks for skies. */
  isOn: boolean
}) {
  const { assetId, version, source } = photo
  // Kept when its last mask goes, so that nobody has to wait for it again.
  const [held, setHeld] = useState<{ assetId: string; subject: MaskSubject }>()
  const masked = subjectOfKind(masks, 'sky')
  const kept = held?.assetId === assetId ? held.subject : undefined
  if (masked && masked.map !== kept?.map) setHeld({ assetId, subject: masked })
  const own = masked ?? kept
  const isFull = !masked && subjectsOf(masks).length >= MAX_SUBJECTS

  const search = useSearch(
    ['sky', assetId, version],
    async (signal) => (await findSubjectMap(assetId, 'sky', signal)).map,
    isOn && source !== undefined && version !== undefined && !own && !isFull,
  )
  const subject: MaskSubject | undefined = own ?? (search.data ? { map: search.data, kind: 'sky' } : undefined)
  const reading = useStarts(photo, subject)

  const now = (): Sought => {
    if (isFull) return { state: 'full', words: noRoomWords('subjects') }
    if (search.data === null || reading.data === null) return none('sky')
    if (!subject) return unanswered(search, 'sky')
    return reading.data ? { state: 'found', subject, starts: reading.data } : unanswered(reading, 'sky')
  }
  const sought = now()
  return {
    sought,
    /** For masks of it. */
    subject,
    /** Whether there is anything to say of it: what was found stays when the server looks for no more. */
    isOffered: isOn || subject !== undefined,
    /** Tries once more what failed. */
    retry: () => {
      if (sought.state === 'failed') void (subject ? reading : search).refetch()
    },
  }
}
