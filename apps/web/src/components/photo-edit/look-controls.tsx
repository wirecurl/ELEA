import { BookmarkPlusIcon } from 'lucide-react'
import { type ComponentProps, useState } from 'react'

import { ActionButton } from '@/components/selection/action-button'
import { isNeutral } from '@/lib/adjustments'
import { asPreset } from '@/lib/base'
import { m } from '@/paraglide/messages'

import { LookPicker } from './look-picker'
import { SavePresetDialog } from './save-preset-dialog'

/** Lays a look or preset on the photo, as strong as wanted, and keeps the settings as a preset. */
export function LookControls(
  props: Pick<
    ComponentProps<typeof LookPicker>,
    'assetId' | 'source' | 'edit' | 'style' | 'disabled' | 'hint' | 'onChange' | 'onSettle'
  >,
) {
  const [saving, setSaving] = useState(false)
  const { edit, disabled } = props
  const adjustments = edit?.adjustments ?? {}
  return (
    <>
      <LookPicker
        {...props}
        layout="panel"
        action={
          <ActionButton
            label={m.edit_look_save()}
            icon={BookmarkPlusIcon}
            inactive={disabled || isNeutral(adjustments)}
            onClick={() => setSaving(true)}
          />
        }
      />
      <SavePresetDialog open={saving} onOpenChange={setSaving} adjustments={asPreset(edit?.raw, adjustments)} />
    </>
  )
}
