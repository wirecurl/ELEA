import { useEffect, useId, useRef } from 'react'

import { useUneditedSource } from '@/components/photo-edit/use-unedited-source'
import { VersionTile } from '@/components/photo-edit/version-tile'
import { Field, FieldTitle } from '@/components/ui/field'
import { ToggleGroup } from '@/components/ui/toggle-group'
import type { Asset } from '@/lib/api/schema.gen'
import type { ShownState } from '@/lib/versions'
import { m } from '@/paraglide/messages'

/** The states of a photo, of which any number can be copied. */
export function VersionChoice({
  photo,
  states,
  chosen,
  onChoose,
}: {
  photo: Asset
  states: readonly ShownState[]
  chosen: readonly ShownState[]
  onChoose: (keys: ReadonlySet<string>) => void
}) {
  const title = useId()
  const strip = useRef<HTMLDivElement>(null)
  useEffect(() => {
    // Among many what goes along would be out of sight.
    strip.current?.querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: 'nearest', inline: 'center' })
  }, [])
  const { source, loader } = useUneditedSource(photo)
  return (
    <Field className="min-w-0">
      <FieldTitle id={title}>{m.versions()}</FieldTitle>
      {loader}
      <ToggleGroup
        ref={strip}
        multiple
        aria-labelledby={title}
        value={chosen.map(({ key }) => key)}
        onValueChange={(keys) => onChoose(new Set(keys))}
        spacing={1}
        className="max-w-full items-start overflow-x-auto p-0.5"
      >
        {states.map((state) => (
          <VersionTile key={state.key} state={state} source={source} checked={chosen.includes(state)} />
        ))}
      </ToggleGroup>
    </Field>
  )
}
