import { toast } from 'sonner'

import { useMediaUrls } from '@/components/media-urls'
import { ASSET_KEYS } from '@/components/selection/asset-keys'
import { isNeutral } from '@/lib/adjustments'
import type { Adjustments } from '@/lib/api/schema.gen'
import { copyColour } from '@/lib/copied-colour'
import { shortcutLabel } from '@/lib/shortcuts'
import { m } from '@/paraglide/messages'

/** Copies the light and colour of a photo and says so with the photo and how to paste them. */
export function useCopyColour() {
  const urls = useMediaUrls()
  return (assetId: string, adjustments: Adjustments | undefined) => {
    if (adjustments === undefined || isNeutral(adjustments)) {
      toast.info(m.colour_copy_none())
      return
    }
    copyColour(adjustments)
    toast.success(m.colour_copied(), {
      description: m.colour_copied_hint({ key: shortcutLabel(ASSET_KEYS.pasteColour) }),
      icon: <img src={urls.thumbnail(assetId)} alt="" className="size-10 max-w-none rounded-md object-cover" />,
      classNames: { icon: 'size-10! mr-2!' },
    })
  }
}
