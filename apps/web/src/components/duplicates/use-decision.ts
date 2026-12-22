import { useMutation, useQueryClient, useSuspenseQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { toast } from 'sonner'

import { dismissDuplicates, duplicatesQuery, meQuery } from '@/lib/api/endpoints'
import type { DuplicateAsset, DuplicateGroup } from '@/lib/api/schema.gen'
import { sendCommand } from '@/lib/commands/send'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/**
 * What the user decides about a group: which asset stays, whose caption and capture time it takes where they differ,
 * and merging or dismissing it. `onDecided` runs once the server took the decision.
 */
export function useDecision(group: DuplicateGroup, trashDays: number, onDecided?: () => void) {
  const queryClient = useQueryClient()
  const { data: me } = useSuspenseQuery(meQuery)
  const [keep, setKeep] = useState(group.assets[0]?.id)
  const [captionFrom, setCaptionFrom] = useState<string>()
  const [captureFrom, setCaptureFrom] = useState<string>()
  const captionMissing = group.captionChoices.length > 0 && !captionFrom
  const captureMissing = group.captureChoices.length > 0 && !captureFrom

  const settled = () => queryClient.invalidateQueries({ queryKey: duplicatesQuery.queryKey })
  const merge = useMutation({
    mutationFn: () =>
      sendCommand({
        type: 'mergeDuplicates',
        groupId: group.id,
        assetIds: group.assets.map((asset) => asset.id),
        keepAssetId: keep,
        captionFrom,
        captureFrom,
      }),
    onSuccess: async () => {
      toast.success(m.duplicates_merged(), {
        description: m.duplicates_merged_note({ days: trashDays }),
      })
      onDecided?.()
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ['timeline'] }),
        queryClient.invalidateQueries({ queryKey: ['assets'] }),
      ])
    },
    onError: toastError,
    onSettled: settled,
  })
  const dismiss = useMutation({
    mutationFn: () => dismissDuplicates(group.id),
    onSuccess: () => {
      toast.success(m.duplicates_dismissed())
      onDecided?.()
    },
    onError: toastError,
    onSettled: settled,
  })
  const pending = merge.isPending || dismiss.isPending

  /** Of a personal copy only the shared library's asset may stay. */
  const keepable = (asset: DuplicateAsset) => group.kind !== 'personalCopy' || asset.libraryId !== me.personalLibraryId

  return {
    keep,
    setKeep: (id: string) => {
      const asset = group.assets.find((entry) => entry.id === id)
      if (asset && keepable(asset)) setKeep(id)
    },
    keepable,
    captionFrom,
    setCaptionFrom,
    captureFrom,
    setCaptureFrom,
    /** What still has to be chosen before merging, or the note about the trash. */
    note:
      captionMissing && captureMissing
        ? m.duplicates_choose()
        : captionMissing
          ? m.duplicates_choose_caption()
          : captureMissing
            ? m.duplicates_choose_capture()
            : m.duplicates_trash_note({ days: trashDays }),
    pending,
    canMerge: !pending && !captionMissing && !captureMissing,
    merge: () => merge.mutate(),
    dismiss: () => dismiss.mutate(),
  }
}
