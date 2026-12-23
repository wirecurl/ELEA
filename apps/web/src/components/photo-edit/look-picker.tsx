import { Radio } from '@base-ui/react/radio'
import { useQuery } from '@tanstack/react-query'
import { cn } from 'cn'
import { useState } from 'react'

import { LoadError } from '@/components/load-error'
import { RadioGroup } from '@/components/ui/radio-group'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { withLook } from '@/lib/adjustments'
import { presetsQuery } from '@/lib/api/endpoints'
import type { Adjustments, PhotoEdit, Preset } from '@/lib/api/schema.gen'
import type { AppliedStyle } from '@/lib/edit-steps'
import { UNEDITED } from '@/lib/photo-edit'
import { builtInStyles, groupsOf, presetsIn, type Style, styleOf, withStyle } from '@/lib/presets'
import { m } from '@/paraglide/messages'

import { EditPreview } from './edit-preview'
import type { PreviewSource } from './use-preview-source'

const BUILT_IN = 'builtIn'
const UNGROUPED = 'ungrouped'
const GROUP = 'group:'
const NONE = 'none'

const collectionOf = ({ group }: Preset) => (typeof group === 'string' ? GROUP + group : UNGROUPED)

function stylesOf(collection: string, presets: readonly Preset[]): Style[] {
  if (collection === BUILT_IN) return builtInStyles()
  return presetsIn(presets, collection === UNGROUPED ? undefined : collection.slice(GROUP.length)).map(styleOf)
}

/**
 * The built-in looks and the user's presets, each as a preview of the very photo with it. `onPick` gets the one chosen
 * laid over `base`, or nothing for none.
 */
export function LookPicker({
  source,
  edit,
  base,
  applied,
  withNone = true,
  disabled,
  onPick,
  className,
}: {
  source: PreviewSource | undefined
  /** The crop and rotation of the previews. */
  edit: PhotoEdit | undefined
  base: Adjustments
  applied: AppliedStyle | undefined
  /** Whether to offer to go without. */
  withNone?: boolean
  disabled: boolean
  onPick: (applied: AppliedStyle | undefined) => void
  /** Lays out the previews. */
  className: string
}) {
  const query = useQuery(presetsQuery)
  const presets = query.data ?? []
  const [chosen, setChosen] = useState<string>()
  const current = presets.find(({ id }) => id === applied?.id)
  const collections = [
    { value: BUILT_IN, label: m.edit_looks_built_in() },
    ...groupsOf(presets).map((group) => ({ value: GROUP + group, label: group })),
    ...(presetsIn(presets, undefined).length > 0 ? [{ value: UNGROUPED, label: m.edit_looks_ungrouped() }] : []),
  ]
  const wanted = chosen ?? (current ? collectionOf(current) : BUILT_IN)
  const collection = collections.some(({ value }) => value === wanted) ? wanted : BUILT_IN
  const styles = stylesOf(collection, presets)
  const tiles: { id: string; name: string; applied?: AppliedStyle }[] = [
    ...(withNone ? [{ id: NONE, name: m.edit_look_none() }] : []),
    ...styles.map(({ id, name, settings, preset }) => ({
      id,
      name,
      applied: { id, name: preset?.name, settings, strength: 100, over: base },
    })),
  ]

  return (
    <div className="flex min-w-0 flex-col gap-3">
      {collections.length > 1 && (
        <Select items={collections} value={collection} onValueChange={(next) => next !== null && setChosen(next)}>
          <SelectTrigger aria-label={m.edit_looks_collection()} className="w-full">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {collections.map(({ value, label }) => (
              <SelectItem key={value} value={value}>
                {label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      )}
      {query.isError && <LoadError error={query.error} onRetry={() => void query.refetch()} />}
      <RadioGroup
        aria-label={m.edit_looks()}
        value={applied ? (applied.id ?? null) : withNone ? NONE : null}
        onValueChange={(next) => {
          if (typeof next === 'string') onPick(tiles.find(({ id }) => id === next)?.applied)
        }}
        disabled={disabled}
        className={className}
      >
        {tiles.map((tile) => (
          <Radio.Root
            key={tile.id}
            value={tile.id}
            className="group flex min-w-0 cursor-pointer flex-col gap-1.5 outline-none data-disabled:cursor-default"
          >
            <EditPreview
              source={source}
              edit={{
                ...(edit ?? UNEDITED),
                adjustments: tile.applied ? withStyle(tile.applied) : withLook(base, undefined),
              }}
              className={cn(
                'aspect-square w-full rounded-lg ring-offset-2 ring-offset-background',
                'group-focus-visible:ring-3 group-focus-visible:ring-ring/60 group-data-checked:ring-2 group-data-checked:ring-primary',
              )}
            />
            <span
              title={tile.name}
              className="w-full truncate text-center text-xs text-muted-foreground group-data-checked:font-medium group-data-checked:text-foreground"
            >
              {tile.name}
            </span>
          </Radio.Root>
        ))}
      </RadioGroup>
      {query.isSuccess && presets.length === 0 && (
        <p className="text-xs text-pretty text-muted-foreground">{m.edit_looks_import_hint()}</p>
      )}
    </div>
  )
}
