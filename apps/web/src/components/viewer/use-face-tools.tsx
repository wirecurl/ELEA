import { ScanFaceIcon, UserPlusIcon } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { Button } from '@/components/ui/button'
import type { Asset } from '@/lib/api/schema.gen'
import type { ActionEntry } from '@/lib/entries'
import { m } from '@/paraglide/messages'

import { AddPerson, MoveFrame } from './face-placing'
import { FaceHints, FaceTags, type ShownPhoto } from './face-tags'
import { GLASS } from './toolbar-button'

export const FACE_KEYS = { names: 'N', add: 'P' }

/**
 * Who is who on the photo in the viewer: names on it once asked for, until the viewer closes, and frames drawn
 * around those the server did not find. `still` is off while something else is over the photo, and `elsewhere`
 * while another picture of it shows than the one the faces were found in, such as that without its edit.
 */
export function useFaceTools(
  asset: Asset | undefined,
  { image, still, elsewhere }: { image: boolean; still: boolean; elsewhere: boolean },
) {
  const [named, setNamed] = useState(false)
  const [marked, setMarked] = useState<string>()
  const [begun, setBegun] = useState<{ assetId: string; moving?: string }>()
  const photo = asset?.kind === 'image' ? asset : undefined
  const editable = photo && photo.trashedAt == null && !elsewhere ? photo : undefined
  const begin = (moving?: string) => editable && setBegun({ assetId: editable.id, moving })
  const end = () => setBegun(undefined)

  const current = begun && editable?.id === begun.assetId ? { asset: editable, moving: begun.moving } : undefined
  const moving = current?.asset.faces.find((face) => face.id === current.moving)
  let tool: ((shown: ShownPhoto) => ReactNode) | undefined
  // Another turn or crop, such as somebody else's edit, starts it anew. As a key, `null` is not the same as none.
  const picture = asset?.edit?.rendering?.geometryId ?? undefined
  if (current && moving)
    tool = (shown) => <MoveFrame key={picture} asset={current.asset} face={moving} shown={shown} onDone={end} />
  else if (current && current.moving === undefined)
    tool = (shown) => <AddPerson key={picture} asset={current.asset} shown={shown} onDone={end} />

  return {
    /** What goes over the photo and moves with it. */
    marks:
      photo && still && !elsewhere && !tool
        ? (shown: ShownPhoto) =>
            named ? (
              <FaceTags key={photo.id} asset={photo} shown={shown} onMove={begin} />
            ) : (
              <FaceHints key={photo.id} asset={photo} shown={shown} marked={marked} onMove={begin} />
            )
        : undefined,
    /** Shows where the face is while something else about it is pointed at. */
    mark: setMarked,
    tool,
    end,
    /** Starts adding somebody, or moving the frame of a face; absent where that cannot be done. */
    begin: editable && begin,
    /** Shows and hides the names. */
    names: (image
      ? [
          {
            key: 'names',
            label: named ? m.viewer_names_hide() : m.viewer_names_show(),
            icon: ScanFaceIcon,
            shortcut: FACE_KEYS.names,
            run: () => setNamed(!named),
          },
        ]
      : []) satisfies ActionEntry[],
    /** Adds somebody to the photo. */
    people: (editable
      ? [
          {
            key: 'add-person',
            label: m.face_add(),
            icon: UserPlusIcon,
            shortcut: FACE_KEYS.add,
            run: () => begin(),
          },
        ]
      : []) satisfies ActionEntry[],
    add: named && editable && (
      <Button
        variant="ghost"
        aria-keyshortcuts={FACE_KEYS.add}
        className={`${GLASS} rounded-full text-foreground`}
        onClick={() => begin()}
      >
        <UserPlusIcon data-icon="inline-start" />
        {m.face_add()}
      </Button>
    ),
  }
}
