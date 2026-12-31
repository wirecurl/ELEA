import { useQueries, useQuery } from '@tanstack/react-query'
import { type ReactNode, useState } from 'react'

import type { CorrectOptions } from '@/components/corrections/use-correction'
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
import { Progress, ProgressLabel } from '@/components/ui/progress'
import { Spinner } from '@/components/ui/spinner'
import { shownResource } from '@/components/viewer/resource'
import { assetQuery, uneditedPreviewUrl } from '@/lib/api/endpoints'
import type { EditStyle } from '@/lib/api/schema.gen'
import { ownOf, resultOf } from '@/lib/edit-style'
import { formatCount, formatWallClock } from '@/lib/format'
import { photoSize, UNEDITED } from '@/lib/photo-edit'
import { agreed } from '@/lib/process'
import { m } from '@/paraglide/messages'

import { EditPreview } from './edit-preview'
import { LookPicker } from './look-picker'
import { STYLED_AT_ONCE } from './use-photo-edits'
import { usePreviewSource } from './use-preview-source'

/** The longer side of the large preview, in pixels. */
const LARGE_SIDE = 640

/** Lays a style on photos and answers whether that changed any. */
type Apply = (
  photos: readonly string[],
  style: EditStyle,
  report: Required<Pick<CorrectOptions, 'onProgress' | 'onLeftOut'>>,
) => Promise<boolean>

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
  onApply: Apply
}) {
  return (
    <Dialog open={open} onOpenChange={(next) => pending || onOpenChange(next)}>
      <DialogContent className="flex flex-col sm:max-w-xl">
        {open && <StyleSteps photos={photos} pending={pending} onApply={onApply} onDone={() => onOpenChange(false)} />}
      </DialogContent>
    </Dialog>
  )
}

/** Asks for the style and lays it on the photos, then says of which it could not be fitted yet. */
function StyleSteps({
  photos,
  pending,
  onApply,
  onDone,
}: {
  photos: readonly string[]
  pending: boolean
  onApply: Apply
  onDone: () => void
}) {
  const [style, setStyle] = useState<EditStyle>()
  const [answered, setAnswered] = useState(0)
  const [late, setLate] = useState<readonly string[]>([])
  const apply = async (ids: readonly string[]) => {
    if (!style) return
    let leftOut: readonly string[] = []
    setAnswered(0)
    const changed = await onApply(ids, style, {
      onProgress: setAnswered,
      onLeftOut: (found) => {
        leftOut = found
      },
    })
    if (leftOut.length > 0) setLate(leftOut)
    else if (changed) onDone()
  }
  const wanted = late.length > 0 ? late : photos
  const footer = (label: string) => (
    <>
      {pending && wanted.length > STYLED_AT_ONCE && (
        <Progress value={answered} max={wanted.length}>
          <ProgressLabel className="font-normal text-muted-foreground tabular-nums">
            {m.style_progress({ done: formatCount(answered), total: formatCount(wanted.length) })}
          </ProgressLabel>
        </Progress>
      )}
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>
          {late.length > 0 ? m.ui_close() : m.ui_cancel()}
        </DialogClose>
        <Button disabled={!style || pending} onClick={() => void apply(wanted)}>
          {pending && <Spinner data-icon="inline-start" />}
          {label}
        </Button>
      </DialogFooter>
    </>
  )
  if (late.length > 0) return <Late photos={late}>{footer(m.error_retry())}</Late>
  return (
    <StyleForm photos={photos} style={style} pending={pending} onChange={setStyle}>
      {footer(m.style_apply({ count: photos.length, shown: formatCount(photos.length) }))}
    </StyleForm>
  )
}

function StyleForm({
  photos,
  style,
  pending,
  onChange,
  children,
}: {
  photos: readonly string[]
  style: EditStyle | undefined
  pending: boolean
  onChange: (style: EditStyle | undefined) => void
  children: ReactNode
}) {
  const [first = ''] = photos
  const asset = useQuery(assetQuery(first)).data
  const [image, setImage] = useState<HTMLImageElement>()
  const preview = image && { width: image.naturalWidth, height: image.naturalHeight }
  const source = usePreviewSource(first, image, asset && preview && photoSize(shownResource(asset), preview))
  // Another style takes the place of the one the photo has.
  const saved = asset?.edit?.settings ?? UNEDITED
  const own = { ...saved, adjustments: ownOf(saved.adjustments, asset?.edit?.style) }
  const chosen = agreed({ ...saved, adjustments: style && resultOf(style) }, saved.adjustments?.process)
  return (
    <>
      <DialogHeader>
        <DialogTitle>{m.style_title({ count: photos.length, shown: formatCount(photos.length) })}</DialogTitle>
        <DialogDescription>{m.style_description()}</DialogDescription>
      </DialogHeader>
      <img src={uneditedPreviewUrl(first)} alt="" hidden onLoad={({ currentTarget }) => setImage(currentTarget)} />
      <EditPreview
        source={source}
        edit={style ? chosen : saved}
        side={LARGE_SIDE}
        className="h-[30svh] w-full shrink-0 rounded-xl object-contain"
      />
      <div className="-mx-1 flex-1 tall:min-h-0 tall:overflow-y-auto">
        <LookPicker
          assetId={first}
          source={source}
          edit={asset && (style ? chosen : own)}
          style={style}
          withNone={false}
          forMany
          disabled={pending}
          layout="dialog"
          onChange={onChange}
          onSettle={() => undefined}
        />
      </div>
      {children}
    </>
  )
}

/** How many of the photos are named. */
const NAMED = 5

/** The photos a style could not be fitted to yet, which are as they were. */
function Late({ photos, children }: { photos: readonly string[]; children: ReactNode }) {
  const names = useQueries({
    queries: photos.slice(0, NAMED).map(assetQuery),
    combine: (assets) =>
      assets.flatMap(({ data }) => {
        if (!data) return []
        const { id, capture } = data
        const taken = capture ? formatWallClock(capture.local) : m.tile_photo()
        return [{ id, name: shownResource(data)?.originalFilename ?? taken }]
      }),
  })
  const more = photos.length - names.length
  return (
    <>
      <DialogHeader>
        <DialogTitle>{m.style_late_title({ count: photos.length, shown: formatCount(photos.length) })}</DialogTitle>
        <DialogDescription>{m.style_late_description()}</DialogDescription>
      </DialogHeader>
      <ul className="flex flex-col gap-1 text-sm">
        {names.map(({ id, name }) => (
          <li key={id} className="truncate">
            {name}
          </li>
        ))}
        {names.length > 0 && more > 0 && (
          <li className="text-muted-foreground">{m.style_late_more({ count: more, shown: formatCount(more) })}</li>
        )}
      </ul>
      {children}
    </>
  )
}
