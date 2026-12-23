import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'

import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Spinner } from '@/components/ui/spinner'
import { shownResource } from '@/components/viewer/resource'
import { assetQuery, uneditedPreviewUrl } from '@/lib/api/endpoints'
import type { AppliedStyle } from '@/lib/edit-steps'
import { formatCount } from '@/lib/format'
import { photoSize, UNEDITED } from '@/lib/photo-edit'
import { withStyle } from '@/lib/presets'
import { m } from '@/paraglide/messages'

import { AmountSlider } from './amount-slider'
import { EditPreview } from './edit-preview'
import { usePreviewSource } from './use-preview-source'
import { LookPicker } from './look-picker'

/** The longer side of the large preview, in pixels. */
const LARGE_SIDE = 640

/** Chooses a look or preset for several photos, shown on the first of them. It stays open while `pending`. */
export function StyleDialog({
  open,
  onOpenChange,
  photos,
  pending,
  onApply,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  photos: readonly string[]
  pending: boolean
  onApply: (style: AppliedStyle) => void
}) {
  return (
    <Dialog open={open} onOpenChange={(next) => pending || onOpenChange(next)}>
      <DialogContent className="flex max-h-[92svh] flex-col sm:max-w-xl">
        {open && <StyleForm photos={photos} pending={pending} onApply={onApply} />}
      </DialogContent>
    </Dialog>
  )
}

function StyleForm({
  photos,
  pending,
  onApply,
}: {
  photos: readonly string[]
  pending: boolean
  onApply: (style: AppliedStyle) => void
}) {
  const [first = ''] = photos
  const asset = useQuery(assetQuery(first)).data
  const [image, setImage] = useState<HTMLImageElement>()
  const [style, setStyle] = useState<AppliedStyle>()
  const preview = image && { width: image.naturalWidth, height: image.naturalHeight }
  const source = usePreviewSource(image, asset && preview && photoSize(shownResource(asset), preview))
  const edit = asset?.edit?.settings ?? UNEDITED
  const base = edit.adjustments ?? {}
  const count = { count: photos.length, shown: formatCount(photos.length) }
  return (
    <>
      <DialogHeader>
        <DialogTitle>{m.style_title(count)}</DialogTitle>
        <DialogDescription>{m.style_description()}</DialogDescription>
      </DialogHeader>
      <img src={uneditedPreviewUrl(first)} alt="" hidden onLoad={({ currentTarget }) => setImage(currentTarget)} />
      <EditPreview
        source={source}
        edit={{ ...edit, adjustments: style ? withStyle(style) : base }}
        side={LARGE_SIDE}
        className="h-[30svh] w-full shrink-0 rounded-xl object-contain"
      />
      <AmountSlider
        label={m.edit_look_strength()}
        value={style?.strength ?? 100}
        neutral={100}
        min={0}
        disabled={!style || pending}
        onChange={(strength) => setStyle((held) => held && { ...held, strength })}
        onSettle={() => undefined}
      />
      <div className="-mx-1 min-h-0 flex-1 overflow-y-auto">
        <LookPicker
          source={source}
          edit={edit}
          base={base}
          applied={style}
          withNone={false}
          disabled={pending}
          onPick={setStyle}
          className="grid-cols-3 gap-x-2.5 gap-y-3 p-1 sm:grid-cols-5"
        />
      </div>
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
        <Button disabled={!style || pending} onClick={() => style && onApply(style)}>
          {pending && <Spinner data-icon="inline-start" />}
          {m.style_apply(count)}
        </Button>
      </DialogFooter>
    </>
  )
}
