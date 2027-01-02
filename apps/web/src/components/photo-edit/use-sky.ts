import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useState } from 'react'

import { findSubjectMap, serverInfoQuery } from '@/lib/api/endpoints'
import type { Mask, MaskSubject } from '@/lib/api/schema.gen'
import { smallPicture } from '@/lib/color/painter'
import { skyTones, type SkyTones } from '@/lib/color/sky'
import { MAX_SUBJECTS, subjectOfKind, subjectsOf } from '@/lib/masks'
import { loadSubject } from '@/lib/subjects'
import { m } from '@/paraglide/messages'

import type { PreviewSource } from './use-preview-source'
import { isGone, problemOf } from './use-subject'

/** How many pixels of the photo tell what its sky is like. */
const READ_PIXELS = 40_000

const LASTING = { staleTime: Infinity, retry: false, refetchOnWindowFocus: false } as const

/** What is known of the sky of a photo. */
export type Sky =
  | { state: 'searching' | 'none' | 'full' }
  | { state: 'failed'; words: string; mayPass: boolean }
  | { state: 'found'; subject: MaskSubject; tones: SkyTones }

/**
 * Looks for the sky of a photo as soon as `source` shows that the photo is there, for as long as the editor is open.
 * `version` tells the files of a photo apart. Masks of the sky tell where it is without a search.
 */
export function useSky({
  assetId,
  version,
  source,
  masks,
  isOn,
}: {
  assetId: string
  version: string | undefined
  source: PreviewSource | undefined
  masks: readonly Mask[]
  /** Whether the server looks for skies. */
  isOn: boolean
}) {
  const queryClient = useQueryClient()
  // Kept when its last mask goes, so that nobody has to wait for it again.
  const [held, setHeld] = useState<{ assetId: string; subject: MaskSubject }>()
  const masked = subjectOfKind(masks, 'sky')
  const kept = held?.assetId === assetId ? held.subject : undefined
  if (masked && masked.map !== kept?.map) setHeld({ assetId, subject: masked })
  const own = masked ?? kept
  const isFull = !masked && subjectsOf(masks).length >= MAX_SUBJECTS

  const search = useQuery({
    queryKey: ['sky', assetId, version],
    queryFn: async ({ signal }) => (await findSubjectMap(assetId, 'sky', signal)).map,
    enabled: isOn && source !== undefined && version !== undefined && !own && !isFull,
    ...LASTING,
  })
  const { error } = search
  useEffect(() => {
    if (isGone(error)) void queryClient.invalidateQueries({ queryKey: serverInfoQuery.queryKey })
  }, [error, queryClient])

  const subject: MaskSubject | undefined = own ?? (search.data ? { map: search.data, kind: 'sky' } : undefined)
  const map = subject?.map
  const reading = useQuery({
    queryKey: ['sky', assetId, version, 'tones', map],
    queryFn: async () => {
      if (!source || map === undefined) throw new Error('nothing to read')
      const subject = await loadSubject(assetId, map)
      const picture = smallPicture(source.picture, READ_PIXELS, 'srgb')
      if (!picture) throw new Error('no canvas for the sky')
      return skyTones(picture, subject) ?? null
    },
    enabled: source !== undefined && map !== undefined,
    ...LASTING,
  })

  const now = (): Sky => {
    if (isFull) return { state: 'full' }
    if (!subject) {
      if (search.data === null) return { state: 'none' }
      if (search.fetchStatus === 'paused') return { state: 'failed', words: m.error_network(), mayPass: true }
      if (!search.error || search.isFetching) return { state: 'searching' }
      return { state: 'failed', ...problemOf(search.error, 'sky') }
    }
    if (reading.data === null) return { state: 'none' }
    if (reading.data) return { state: 'found', subject, tones: reading.data }
    if (reading.fetchStatus === 'paused') return { state: 'failed', words: m.error_network(), mayPass: true }
    if (!reading.error || reading.isFetching) return { state: 'searching' }
    return { state: 'failed', words: m.error_sky_failed(), mayPass: true }
  }
  const sky = now()
  return {
    sky,
    /** For masks of it. */
    subject,
    /** Whether there is anything to say of it: what was found stays when the server looks for no more. */
    isOffered: isOn || subject !== undefined,
    /** Tries once more what failed. */
    retry: () => {
      if (sky.state === 'failed') void (subject ? reading : search).refetch()
    },
  }
}

export type SkyTool = ReturnType<typeof useSky>
