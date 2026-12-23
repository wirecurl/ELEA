import { useQueries, useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef } from 'react'

import { assetQuery } from '@/lib/api/endpoints'
import { refreshPictures } from '@/lib/commands/cache'
import { type DrawnEdit, drawnEdits, releaseDrawnEdits, useDrawnEdits } from '@/lib/drawn-edits'
import { sameEdit } from '@/lib/photo-edit'

import { editOf, isDrawing, showEdit, tellFailed } from './show-edits'

/** Lets go of a picture drawn here once the server has its own, or cannot make one, and the lists know of that. */
export function DrawnHandover() {
  const queryClient = useQueryClient()
  const held = [...useDrawnEdits()]
  const assets = useQueries({ queries: held.map(([id]) => assetQuery(id)) })
  const leaving = useRef(new WeakSet<DrawnEdit>())

  useEffect(() => {
    const done = held.filter(([id, entry], index) => {
      const { data, isError } = assets[index] ?? {}
      if (leaving.current.has(entry) || !(data || isError)) return false
      const now = data && editOf(data)
      if (now?.state === 'pending') {
        if (!sameEdit(now.settings, entry.edit) && !isDrawing(id)) void showEdit(queryClient, id)
        return false
      }
      if (now?.state === 'failed') tellFailed()
      return true
    })
    if (done.length === 0) return
    for (const [, entry] of done) leaving.current.add(entry)
    void refreshPictures(queryClient).then(() => releaseDrawnEdits(done))
  })

  useEffect(() => () => releaseDrawnEdits(drawnEdits()), [])

  return null
}
