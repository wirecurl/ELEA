import { ScanFaceIcon } from 'lucide-react'
import { useState } from 'react'

import type { Asset } from '@/lib/api/schema.gen'
import { loadNamesShown, saveNamesShown } from '@/lib/names-shown'
import { m } from '@/paraglide/messages'

import { FaceHints, FaceTags, type ShownPhoto } from './face-tags'
import { GLASS, ToolbarButton } from './toolbar-button'

/**
 * Who is who on the photo in the viewer: names on it once asked for, which stays for the next photos. `still` is off
 * while something else plays over the photo.
 */
export function useFaceTools(asset: Asset | undefined, { image, still }: { image: boolean; still: boolean }) {
  const [named, setNamed] = useState(loadNamesShown)
  const photo = asset?.kind === 'image' ? asset : undefined
  const toggle = () => {
    setNamed(!named)
    saveNamesShown(!named)
  }

  return {
    /** What goes over the photo and moves with it. */
    marks:
      photo && still
        ? (shown: ShownPhoto) =>
            named ? (
              <FaceTags key={photo.id} asset={photo} shown={shown} />
            ) : (
              <FaceHints key={photo.id} asset={photo} shown={shown} />
            )
        : undefined,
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
    /** Says whether it took the key. */
    onKey: (key: string) => {
      if (key !== 'n' || !image) return false
      toggle()
      return true
    },
  }
}
