import { toast } from 'sonner'

import { useMediaUrls } from '@/components/media-urls'
import { ASSET_KEYS } from '@/components/selection/asset-keys'
import { isNeutral } from '@/lib/adjustments'
import type { EditStyle, PhotoEdit } from '@/lib/api/schema.gen'
import { copyColour } from '@/lib/copied-colour'
import { styleIn } from '@/lib/edit-style'
import { styleWords } from '@/lib/edit-words'
import { shortcutLabel } from '@/lib/shortcuts'
import { m } from '@/paraglide/messages'

/** Copies the light and colour of a photo and says so with the photo and how to paste them. */
export function useCopyColour() {
  const urls = useMediaUrls()
  return (
    assetId: string,
    { adjustments, raw }: Pick<Partial<PhotoEdit>, 'adjustments' | 'raw'> = {},
    kept?: EditStyle | null,
  ) => {
    if (adjustments === undefined || isNeutral(adjustments)) {
      toast.info(m.colour_copy_none())
      return
    }
    copyColour(adjustments, kept, raw)
    const style = styleIn(adjustments, kept)
    const hint = m.colour_copied_hint({ key: shortcutLabel(ASSET_KEYS.pasteColour) })
    toast.success(m.colour_copied(), {
      description: style ? `${styleWords({ ...style, exact: kept?.exact })}. ${hint}` : hint,
      icon: <img src={urls.thumbnail(assetId)} alt="" className="size-10 max-w-none rounded-md object-cover" />,
      classNames: { icon: 'size-10! mr-2!' },
    })
  }
}
