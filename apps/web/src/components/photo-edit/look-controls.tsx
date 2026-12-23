import { BookmarkPlusIcon } from 'lucide-react'
import { type ComponentProps, useState } from 'react'

import { Button } from '@/components/ui/button'
import { isNeutral } from '@/lib/adjustments'
import { m } from '@/paraglide/messages'

import { LookPicker } from './look-picker'
import { SavePresetDialog } from './save-preset-dialog'

/** Lays a look or preset on the photo, as strong as wanted, and keeps the settings as a preset. */
export function LookControls(
  props: Pick<
    ComponentProps<typeof LookPicker>,
    'assetId' | 'source' | 'edit' | 'style' | 'disabled' | 'onChange' | 'onSettle'
  >,
) {
  const [saving, setSaving] = useState(false)
  const { edit, disabled } = props
  const adjustments = edit?.adjustments ?? {}
  return (
    <>
      <LookPicker {...props} layout="panel" />
      <Button
        variant="outline"
        disabled={disabled || isNeutral(adjustments)}
        onClick={() => setSaving(true)}
        className="shrink-0"
      >
        <BookmarkPlusIcon data-icon="inline-start" />
        {m.edit_look_save()}
      </Button>
      <SavePresetDialog open={saving} onOpenChange={setSaving} adjustments={adjustments} />
    </>
  )
}
