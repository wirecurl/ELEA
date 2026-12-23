import { useNavigate } from '@tanstack/react-router'
import { FunnelIcon, PlusIcon } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { CreateSmartAlbumDialog } from '@/components/albums/smart-album-dialog'
import { NameDialog } from '@/components/name-dialog'
import { useCommand } from '@/lib/commands/use-command'
import type { ActionEntry } from '@/lib/entries'
import { uuidv7 } from '@/lib/uuid'
import { m } from '@/paraglide/messages'

/** Creates an album to be filled by hand or by criteria, and goes there. `dialogs` must stay rendered. */
export function useNewAlbum(onCreated?: () => void): {
  byHand: ActionEntry
  smart: ActionEntry
  dialogs: ReactNode
} {
  const command = useCommand()
  const navigate = useNavigate()
  const [asking, setAsking] = useState(false)
  const [choosing, setChoosing] = useState(false)
  return {
    byHand: { key: 'new-album', label: m.menu_album_new(), icon: PlusIcon, run: () => setAsking(true) },
    smart: { key: 'new-smart-album', label: m.menu_smart_new(), icon: FunnelIcon, run: () => setChoosing(true) },
    dialogs: (
      <>
        <NameDialog
          open={asking}
          onOpenChange={setAsking}
          title={m.album_new()}
          submit={m.album_create()}
          onSubmit={async (name) => {
            const albumId = uuidv7()
            await command.mutateAsync({ type: 'createAlbum', albumId, name })
            onCreated?.()
            void navigate({ to: '/albums/$albumId', params: { albumId } })
          }}
        />
        <CreateSmartAlbumDialog open={choosing} onOpenChange={setChoosing} onCreated={onCreated} />
      </>
    ),
  }
}
