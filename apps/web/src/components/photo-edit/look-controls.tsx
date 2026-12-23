import { useQuery } from '@tanstack/react-query'
import { BookmarkPlusIcon } from 'lucide-react'
import { useState } from 'react'

import { Button } from '@/components/ui/button'
import { isNeutral } from '@/lib/adjustments'
import { presetsQuery } from '@/lib/api/endpoints'
import type { Adjustments, PhotoEdit } from '@/lib/api/schema.gen'
import type { AppliedStyle } from '@/lib/edit-steps'
import { appliedTo, builtInStyles, notesOf, styleOf, withStyle } from '@/lib/presets'
import { m } from '@/paraglide/messages'

import { AmountSlider } from './amount-slider'
import type { PreviewSource } from './use-preview-source'
import { LookPicker } from './look-picker'
import { SavePresetDialog } from './save-preset-dialog'

/** Lays a built-in look or a preset over the photo, as strong as wanted, and keeps the settings as a preset. */
export function LookControls({
  source,
  edit,
  adjustments,
  applied: last,
  disabled,
  onApply,
  onSettle,
}: {
  source: PreviewSource | undefined
  edit: PhotoEdit | undefined
  adjustments: Adjustments
  /** What the last step laid over the photo. */
  applied: AppliedStyle | undefined
  disabled: boolean
  onApply: (adjustments: Adjustments, applied: AppliedStyle | undefined, subject?: string) => void
  onSettle: () => void
}) {
  const [saving, setSaving] = useState(false)
  const presets = useQuery(presetsQuery).data ?? []
  const applied = appliedTo(adjustments, last, [...builtInStyles(), ...presets.map(styleOf)])
  const notes = notesOf(presets.find(({ id }) => id === applied?.id)?.notes ?? [])

  return (
    <>
      <AmountSlider
        label={m.edit_look_strength()}
        value={applied?.strength ?? 100}
        neutral={100}
        min={0}
        disabled={disabled || !applied}
        onChange={(strength) => {
          if (!applied) return
          const next = { ...applied, strength }
          onApply(withStyle(next), next, 'strength')
        }}
        onSettle={onSettle}
      />
      <LookPicker
        source={source}
        edit={edit}
        base={applied?.over ?? adjustments}
        applied={applied}
        disabled={disabled}
        onPick={(next) => onApply(next ? withStyle(next) : (applied?.over ?? adjustments), next)}
        // A strip below the photo where there is little room.
        className="gap-x-2.5 gap-y-3 p-1 max-lg:auto-cols-[5rem] max-lg:grid-flow-col max-lg:overflow-x-auto max-lg:pb-3 lg:grid-cols-3"
      />
      {notes.map((note) => (
        <p key={note} className="text-xs text-pretty text-muted-foreground">
          {note}
        </p>
      ))}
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
