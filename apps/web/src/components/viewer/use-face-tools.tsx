import { ScanFaceIcon, UserPlusIcon } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { Button } from '@/components/ui/button'
import type { Asset } from '@/lib/api/schema.gen'
import { loadNamesShown, saveNamesShown } from '@/lib/names-shown'
import { m } from '@/paraglide/messages'

import { AddPerson, MoveFrame } from './face-placing'
import { FaceHints, FaceTags, type ShownPhoto } from './face-tags'
import { GLASS, ToolbarButton } from './toolbar-button'

/**
 * Who is who on the photo in the viewer: names on it once asked for, which stays for the next photos, and frames
 * drawn around those the server did not find. `still` is off while something else plays over the photo.
 */
export function useFaceTools(asset: Asset | undefined, { image, still }: { image: boolean; still: boolean }) {
  const [named, setNamed] = useState(loadNamesShown)
  const [begun, setBegun] = useState<{ assetId: string; moving?: string }>()
  const photo = asset?.kind === 'image' ? asset : undefined
  const editable = photo && photo.trashedAt == null ? photo : undefined
  const begin = (moving?: string) => editable && setBegun({ assetId: editable.id, moving })
  const end = () => setBegun(undefined)
  const toggle = () => {
    setNamed(!named)
    saveNamesShown(!named)
  }

  const current = begun && editable?.id === begun.assetId ? { asset: editable, moving: begun.moving } : undefined
  const moving = current?.asset.faces.find((face) => face.id === current.moving)
  let tool: ((shown: ShownPhoto) => ReactNode) | undefined
  if (current && moving) tool = (shown) => <MoveFrame asset={current.asset} face={moving} shown={shown} onDone={end} />
  else if (current && current.moving === undefined)
    tool = (shown) => <AddPerson asset={current.asset} shown={shown} onDone={end} />

  return {
    /** What goes over the photo and moves with it. */
    marks:
      photo && still && !tool
        ? (shown: ShownPhoto) =>
            named ? (
              <FaceTags key={photo.id} asset={photo} shown={shown} onMove={begin} />
            ) : (
              <FaceHints key={photo.id} asset={photo} shown={shown} />
            )
        : undefined,
    tool,
    end,
    /** Starts adding somebody, or moving the frame of a face; absent where that cannot be done. */
    begin: editable && begin,
    button: image && (
      <ToolbarButton
        label={m.viewer_names()}
        shortcut={{ key: 'N', hint: 'N' }}
        pressed={named}
        onClick={toggle}
        className={`${GLASS} aria-pressed:bg-primary aria-pressed:text-primary-foreground`}
      >
        <ScanFaceIcon />
      </ToolbarButton>
    ),
    add: named && editable && (
      <Button
        variant="ghost"
        aria-keyshortcuts="P"
        className={`${GLASS} rounded-full text-foreground`}
        onClick={() => begin()}
      >
        <UserPlusIcon data-icon="inline-start" />
        {m.face_add()}
      </Button>
    ),
    /** Says whether it took the key. */
    onKey: (key: string) => {
      if (key === 'n' && image) toggle()
      else if (key === 'p' && editable) begin()
      else return false
      return true
    },
  }
}
