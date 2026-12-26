import { useQueryClient } from '@tanstack/react-query'
import { CircleSlashIcon } from 'lucide-react'

import type { ActionAsset } from '@/components/selection/action-asset'
import { withStacks } from '@/components/selection/stacks'
import type { PhotoContent } from '@/lib/api/schema.gen'
import { collectionName, contentOf } from '@/lib/collections'
import type { ActionEntry } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import type { TimelineOf } from '@/lib/timeline/views'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { useContentCorrection } from './use-content-correction'

const NOT: Record<PhotoContent, () => string> = {
  document: m.content_not_document,
  receipt: m.content_not_receipt,
  handwriting: m.content_not_handwriting,
  illustration: m.content_not_illustration,
}

/** Takes photos out of a collection that they were recognised for; in other timelines there is nothing to correct. */
export function useContentPhotos(of: TimelineOf) {
  const queryClient = useQueryClient()
  const { correct } = useContentCorrection()
  const { collection } = of
  const content = contentOf(collection)

  const remove = async (assets: readonly ActionAsset[]) => {
    if (!content || !collection) return false
    const ids = (await withStacks(queryClient, of, assets)).map(({ id }) => id)
    const made = await correct(ids, [{ content, belongs: false }], (count) =>
      m.content_removed({ count, shown: formatCount(count), collection: collectionName(collection) }),
    )
    return made.length > 0
  }

  return {
    /** The correction of these assets; `onDone` follows once they are no longer in the collection. */
    entries: (assets: readonly ActionAsset[], onDone: () => void): ActionEntry[] =>
      content
        ? [
            {
              key: 'not-content',
              label: NOT[content](),
              icon: CircleSlashIcon,
              run: () => void remove(assets).then((removed) => removed && onDone(), toastError),
            },
          ]
        : [],
  }
}
