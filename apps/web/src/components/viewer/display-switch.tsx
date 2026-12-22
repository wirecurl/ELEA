import { ApertureIcon, ImageIcon } from 'lucide-react'
import { toast } from 'sonner'

import { ActionButton } from '@/components/selection/action-button'
import type { Asset, AssetResource } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import { m } from '@/paraglide/messages'

// The server shows only a RAW it could read, and only read files carry a MIME type.
const isRaw = (resource: AssetResource) =>
  resource.cameraRaw && resource.mimeType != null && (resource.role === 'photo' || resource.role === 'alternatePhoto')
const isProcessed = (resource: AssetResource) =>
  !resource.cameraRaw && (resource.role === 'photo' || resource.role === 'fullSizePhoto')

/** The processed file's format as people know it, such as JPEG or HEIC. */
function processedFormat(asset: Asset): string | undefined {
  const subtype = asset.resources.find(isProcessed)?.mimeType?.split('/')[1]
  if (subtype === undefined) return undefined
  return subtype === 'heif' ? 'HEIC' : subtype.toUpperCase()
}

/** Whether the asset is a RAW pair, so it can show either file. */
const isRawPair = (asset: Asset) => asset.resources.some(isRaw) && asset.resources.some(isProcessed)

/** Switches a RAW pair between showing its RAW and its processed file. */
export function DisplaySwitch({ asset, className }: { asset: Asset; className?: string }) {
  const command = useCommand()
  if (!isRawPair(asset)) return null
  const format = processedFormat(asset)
  const processed = format ? m.viewer_show_format({ format }) : m.viewer_show_processed()
  const showsRaw = asset.display === 'raw'
  return (
    <ActionButton
      label={showsRaw ? processed : m.viewer_show_raw()}
      icon={showsRaw ? ImageIcon : ApertureIcon}
      className={className}
      onClick={() =>
        command.mutate(
          { type: 'setDisplay', assetIds: [asset.id], display: showsRaw ? 'processed' : 'raw' },
          { onSuccess: () => toast.success(showsRaw ? m.viewer_showing_processed() : m.viewer_showing_raw()) },
        )
      }
    />
  )
}
