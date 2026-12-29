import { useQueryClient } from '@tanstack/react-query'
import { Grid2x2Icon } from 'lucide-react'
import { useContext } from 'react'
import { toast } from 'sonner'

import { MediaUrlsContext } from '@/components/media-urls'
import type { ActionAsset } from '@/components/selection/action-asset'
import { standsForStack, withStacks } from '@/components/selection/stacks'
import { nearbyPhotosQuery } from '@/lib/api/endpoints'
import type { Dated } from '@/lib/capture-time'
import { COMPARE_KEY, LEAST_COMPARED, MOST_COMPARED } from '@/lib/comparison'
import type { ActionEntry } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import type { TimelineOf } from '@/lib/timeline/views'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { type Compared, ComparisonContext } from './comparison-context'
import type { Entry } from './use-compared-photos'

type Picked = Dated & Pick<ActionAsset, 'kind' | 'stack'> & Pick<Entry, 'picture'>

const blockOf = (count: number) =>
  count < LEAST_COMPARED
    ? m.compare_too_few({ least: LEAST_COMPARED, most: MOST_COMPARED })
    : count > MOST_COMPARED
      ? m.compare_too_many({ most: MOST_COMPARED, shown: formatCount(count) })
      : undefined

interface Options extends Pick<Compared, 'onTrashed'> {
  /** The timeline whose stacks the assets stand for. */
  stacks?: TimelineOf
  /** Opens the comparison where a dialog is open already, which else keeps the focus; the page does by itself. */
  show?: (compared: Compared) => void
}

/**
 * Compares the photos among the assets, of a stack all that the timeline of `stacks` shows, and a single photo of the
 * user's libraries with similar ones taken around it. Its key always answers; `look` holds the entry of a menu, which
 * is left out where there is nothing to compare.
 */
export function useComparison(
  assets: readonly Picked[],
  { stacks, show: own, onTrashed }: Options = {},
): { entry: ActionEntry; look: readonly ActionEntry[] } {
  const queryClient = useQueryClient()
  const page = useContext(ComparisonContext)
  const show = own ?? page
  const urls = useContext(MediaUrlsContext)
  const photosOf = (list: readonly Picked[]) => list.filter(({ kind }) => kind === 'image')
  const photos = photosOf(assets)
  const count = photos.reduce((sum, { stack }) => sum + (stacks && stack ? stack.size : 1), 0)

  const start = async () => {
    const all = stacks && photos.some(standsForStack) ? await withStacks(queryClient, stacks, photos) : photos
    const compared = photosOf(all)
    // A stack may have changed since the timeline was loaded.
    const blocked = blockOf(compared.length)
    if (blocked) return void toast.info(m.compare(), { description: blocked })
    const videos = assets.length - photos.length
    if (videos > 0) toast.info(m.compare_videos({ count: videos, shown: formatCount(videos) }))
    show({ entries: compared.map(({ id, picture }) => ({ id, picture })), urls, onTrashed })
  }
  const [single] = assets
  if (single && assets.length === 1 && count === 1 && !single.picture) {
    const startNearby = async () => {
      const near = await queryClient.fetchQuery(nearbyPhotosQuery(single.id))
      if (near.length < LEAST_COMPARED) return void toast.info(m.compare_nearby_none())
      show({ entries: near.map(({ id }) => ({ id })), urls, from: single.id, onTrashed })
    }
    const nearby: ActionEntry = {
      key: 'compare-nearby',
      label: m.compare_nearby(),
      icon: Grid2x2Icon,
      shortcut: COMPARE_KEY,
      run: () => void startNearby().catch(toastError),
    }
    return { entry: nearby, look: [nearby] }
  }
  const entry: ActionEntry = {
    key: 'compare',
    label: m.compare(),
    icon: Grid2x2Icon,
    shortcut: COMPARE_KEY,
    blocked:
      single?.kind === 'video' && assets.length === 1 ? m.compare_videos({ count: 1, shown: '1' }) : blockOf(count),
    run: () => void start().catch(toastError),
  }
  return { entry, look: count < LEAST_COMPARED ? [] : [entry] }
}
