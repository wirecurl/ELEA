import { CheckIcon } from 'lucide-react'
import type { ComponentProps } from 'react'

import { ToggleGroupItem } from '@/components/ui/toggle-group'
import { type ShownState, stateName } from '@/lib/versions'
import { m } from '@/paraglide/messages'

import { EditPreview } from './edit-preview'
import type { PreviewSource } from './use-preview-source'

/** A state of a photo as a small picture above its name, to be pressed. `checked` has a tick in its corner. */
export function VersionTile({
  state,
  source,
  checked,
  ...props
}: Omit<ComponentProps<typeof ToggleGroupItem>, 'value' | 'children' | 'className'> & {
  state: ShownState
  source: PreviewSource | undefined
  checked: boolean
}) {
  const name = stateName(state)
  const isNamed = state.name !== undefined || state.isOriginal
  return (
    <ToggleGroupItem
      {...props}
      value={state.key}
      aria-label={state.isCurrent && isNamed ? m.versions_current({ name }) : name}
      className="group h-auto w-20 flex-col gap-1 rounded-xl p-1 text-xs font-normal opacity-80 aria-pressed:font-medium aria-pressed:opacity-100"
    >
      <span className="relative w-full">
        <EditPreview
          source={source}
          edit={state.edit}
          className="block h-14 w-full rounded-lg group-aria-pressed:ring-2 group-aria-pressed:ring-primary"
        />
        {checked && (
          <span className="absolute right-1 bottom-1 flex size-4 items-center justify-center rounded-full bg-primary text-primary-foreground shadow">
            <CheckIcon className="size-3" />
          </span>
        )}
      </span>
      <span className="line-clamp-2 w-full text-center text-balance wrap-anywhere whitespace-normal">{name}</span>
    </ToggleGroupItem>
  )
}
