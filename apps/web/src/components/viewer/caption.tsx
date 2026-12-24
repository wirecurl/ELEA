import { PencilIcon } from 'lucide-react'
import { type FormEvent, type KeyboardEvent, useId, useState } from 'react'

import { IconButton } from '@/components/icon-button'
import { Button } from '@/components/ui/button'
import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field'
import { Spinner } from '@/components/ui/spinner'
import { Textarea } from '@/components/ui/textarea'
import type { Asset } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** The server keeps at most this many characters after trimming. */
export const CAPTION_MAX_LENGTH = 2000

const lengthOf = (caption: string) => [...caption.trim()].length

/** An asset's caption, edited in place; an empty one removes it. */
export function Caption({ asset }: { asset: Asset }) {
  const [editing, setEditing] = useState(false)
  if (editing) return <CaptionForm asset={asset} onClose={() => setEditing(false)} />
  if (!asset.caption) {
    return (
      <Button variant="ghost" size="sm" className="-ml-2 self-start" onClick={() => setEditing(true)}>
        <PencilIcon data-icon="inline-start" />
        {m.caption_add()}
      </Button>
    )
  }
  return (
    <section aria-label={m.info_caption()} className="flex items-start gap-2">
      <p className="min-w-0 flex-1 text-base whitespace-pre-wrap [overflow-wrap:anywhere]">{asset.caption}</p>
      <IconButton size="icon-sm" label={m.caption_edit()} onClick={() => setEditing(true)}>
        <PencilIcon />
      </IconButton>
    </section>
  )
}

function CaptionForm({ asset, onClose }: { asset: Asset; onClose: () => void }) {
  const id = useId()
  const command = useCommand()
  const [caption, setCaption] = useState(asset.caption ?? '')
  const length = lengthOf(caption)
  const tooLong = length > CAPTION_MAX_LENGTH

  const save = (event?: FormEvent) => {
    event?.preventDefault()
    if (tooLong || command.isPending) return
    const trimmed = caption.trim()
    command.mutate(
      { type: 'setCaption', assetId: asset.id, caption: trimmed === '' ? null : trimmed },
      { onSuccess: onClose },
    )
  }
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      // Escape leaves the field, not the viewer around it.
      event.stopPropagation()
      event.preventDefault()
      onClose()
    } else if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
      save()
    }
  }

  return (
    <form noValidate onSubmit={save} className="flex flex-col gap-2">
      <Field data-invalid={tooLong}>
        <FieldLabel htmlFor={id}>{m.info_caption()}</FieldLabel>
        <Textarea
          id={id}
          value={caption}
          autoFocus
          aria-invalid={tooLong}
          aria-describedby={`${id}-count`}
          aria-keyshortcuts="Control+Enter Meta+Enter"
          className="max-h-60"
          onChange={(event) => setCaption(event.target.value)}
          onKeyDown={onKeyDown}
        />
        {tooLong ? (
          <FieldError id={`${id}-count`}>{m.caption_too_long({ max: formatCount(CAPTION_MAX_LENGTH) })}</FieldError>
        ) : (
          <FieldDescription id={`${id}-count`} className="tabular-nums">
            {m.caption_count({ length: formatCount(length), max: formatCount(CAPTION_MAX_LENGTH) })}
          </FieldDescription>
        )}
      </Field>
      <div className="flex justify-end gap-2">
        <Button type="button" variant="outline" size="sm" disabled={command.isPending} onClick={onClose}>
          {m.ui_cancel()}
        </Button>
        <Button type="submit" size="sm" disabled={tooLong || command.isPending}>
          {command.isPending && <Spinner data-icon="inline-start" />}
          {m.ui_save()}
        </Button>
      </div>
    </form>
  )
}
