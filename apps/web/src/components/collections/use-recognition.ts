import { useQuery } from '@tanstack/react-query'

import { collectionProgressQuery } from '@/lib/api/endpoints'
import type { Collection, TimelineScope } from '@/lib/api/schema.gen'
import { isRecognised } from '@/lib/collections'
import { isUnfinished, recognitionNote, recognitionOf } from '@/lib/recognition'
import { m } from '@/paraglide/messages'

/** How far the server is with finding out what a collection holds; one that goes by the files has nothing to say. */
export function useRecognition(collection: Collection | undefined, scope: TimelineScope) {
  const recognised = isRecognised(collection)
  const progress = useQuery({ ...collectionProgressQuery(scope), enabled: recognised })
  if (!collection || !recognised) return { pending: false, unfinished: false }
  if (progress.isError && !progress.data) return { pending: false, unfinished: true, note: m.recognition_unknown() }
  const recognition = progress.data && recognitionOf(collection, progress.data)
  return {
    pending: recognition === undefined,
    /** Whether there may be more in it than is shown. */
    unfinished: recognition !== undefined && isUnfinished(recognition),
    note: recognition && recognitionNote(recognition),
  }
}
