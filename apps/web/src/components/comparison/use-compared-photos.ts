import { useQueries, type UseQueryResult } from '@tanstack/react-query'
import { useCallback, useMemo } from 'react'

import { useMediaUrls } from '@/components/media-urls'
import { zoomOriginal } from '@/components/viewer/resource'
import type { PanePicture } from '@/components/zoom/zoom-pane'
import { isApiError } from '@/lib/api/client'
import { assetQuery } from '@/lib/api/endpoints'
import type { Asset, PublicAsset } from '@/lib/api/schema.gen'
import { useDrawnEdits } from '@/lib/drawn-edits'

/** A photo to compare; `picture` is all an album tells of one that is not in the user's libraries. */
export interface Entry {
  id: string
  picture?: PublicAsset
}

export interface ComparedPhoto {
  id: string
  /** Missing for a photo the user only sees through an album. */
  asset?: Asset
  capturedLocal?: string | null
  picture: PanePicture
}

/** The photos to compare as they are now, those that are `gone` meanwhile and those that could not be loaded. */
export function useComparedPhotos(entries: readonly Entry[]) {
  const urls = useMediaUrls()
  const drawn = useDrawnEdits()
  const own = useMemo(() => entries.filter(({ picture }) => !picture).map(({ id }) => id), [entries])
  const { assets, gone, failed, pending } = useQueries({
    queries: own.map(assetQuery),
    combine: useCallback(
      (results: UseQueryResult<Asset>[]) => ({
        assets: new Map(results.flatMap(({ data }) => (data ? [[data.id, data] as const] : []))),
        gone: new Set(own.filter((_, index) => isLost(results[index]))),
        failed: new Map(
          own.flatMap((id, index) => {
            const result = results[index]
            return result?.isError && !result.data && !isLost(result) ? [[id, result] as const] : []
          }),
        ),
        pending: results.some(({ isPending }) => isPending),
      }),
      [own],
    ),
  })

  const photos = useMemo(() => {
    const photoOf = ({ id, picture }: Entry): ComparedPhoto[] => {
      const asset = assets.get(id)
      const shown = picture ?? asset
      if (!shown) return []
      const edit = drawn.get(id)
      return [
        {
          id,
          asset,
          capturedLocal: picture ? picture.capturedLocal : asset?.capture?.local,
          picture: {
            thumbnail: urls.thumbnail(id, shown.thumbhash),
            preview: urls.preview(id, shown.thumbhash),
            thumbhash: edit ? undefined : shown.thumbhash,
            pixels: edit
              ? { width: edit.image.naturalWidth, height: edit.image.naturalHeight }
              : { width: shown.width ?? 0, height: shown.height ?? 0 },
            full: asset && !edit ? zoomOriginal(asset) : undefined,
          },
        },
      ]
    }
    return new Map(entries.flatMap(photoOf).map((photo) => [photo.id, photo]))
  }, [entries, assets, drawn, urls])

  return { photos, gone, failed, pending }
}

/** Whether a photo has left the user's libraries or lies in the trash. */
const isLost = (result: UseQueryResult<Asset> | undefined) =>
  result !== undefined && (isApiError(result.error, 'asset_not_found') || result.data?.trashedAt != null)
