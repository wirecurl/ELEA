import { type QueryKey, useQuery, useQueryClient, type UseQueryResult } from '@tanstack/react-query'
import { useEffect } from 'react'

import { serverInfoQuery } from '@/lib/api/endpoints'
import type { MaskSubject } from '@/lib/api/schema.gen'
import { smallPicture } from '@/lib/color/painter'
import { skyTones } from '@/lib/color/sky'
import { subjectTones } from '@/lib/color/surroundings'
import { type Starts, startsOnSky, startsOnSubject } from '@/lib/improvements'
import { loadSubject } from '@/lib/subjects'
import { m } from '@/paraglide/messages'

import type { PreviewSource } from './use-preview-source'
import { isGone, NONE, problemOf, SEARCHING, type SoughtKind } from './use-subject'

/** How many pixels of the photo tell what suits it. */
const READ_PIXELS = 40_000

const LASTING = { staleTime: Infinity, retry: false, refetchOnWindowFocus: false } as const

/** What is known of the part of a photo that is to be improved. */
export type Sought =
  /** Nobody asked for it yet. */
  | { state: 'unasked' }
  | { state: 'searching' | 'none' | 'full'; words: string }
  | { state: 'failed'; words: string; mayPass: boolean }
  | { state: 'found'; subject: MaskSubject; starts: Starts }

/** A search of the server that begins by itself and ends with the editor. Its failures are for those who ask. */
export function useSearch<T>(queryKey: QueryKey, find: (signal: AbortSignal) => Promise<T>, enabled: boolean) {
  const queryClient = useQueryClient()
  const search = useQuery({ queryKey, queryFn: ({ signal }) => find(signal), enabled, ...LASTING })
  const { error } = search
  useEffect(() => {
    if (isGone(error)) void queryClient.invalidateQueries({ queryKey: serverInfoQuery.queryKey })
  }, [error, queryClient])
  return search
}

/** Which improvements suit the `subject` of a photo and how strong they begin, `null` where there is nothing of it. */
export function useStarts(
  { assetId, version, source }: { assetId: string; version: string | undefined; source: PreviewSource | undefined },
  subject: MaskSubject | undefined,
) {
  return useQuery({
    queryKey: ['improvement', assetId, version, subject],
    queryFn: async (): Promise<Starts | null> => {
      if (!source || !subject) throw new Error('nothing to read')
      const place = await loadSubject(assetId, subject.map)
      const picture = smallPicture(source.picture, READ_PIXELS, 'srgb')
      if (!picture) throw new Error('no canvas for the photo')
      if (subject.kind === 'sky') {
        const tones = skyTones(picture, place)
        return tones ? startsOnSky(tones) : null
      }
      const tones = subjectTones(picture, place)
      return tones ? startsOnSubject(tones) : null
    },
    enabled: source !== undefined && subject !== undefined,
    ...LASTING,
  })
}

export const none = (kind: SoughtKind): Sought => ({ state: 'none', words: NONE[kind]() })

/** What there is to say of a search without an answer, or of what was to be read where something was found. */
export function unanswered({ error, isFetching, fetchStatus }: UseQueryResult, kind: SoughtKind): Sought {
  if (fetchStatus === 'paused') return { state: 'failed', words: m.error_network(), mayPass: true }
  if (error && !isFetching) return { state: 'failed', ...problemOf(error, kind) }
  return { state: 'searching', words: `${SEARCHING[kind]()} ${m.edit_subject_searching_about()}` }
}
