import { Radio } from '@base-ui/react/radio'
import { cn } from 'cn'

import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import type { PhotoEdit } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

import { EditPreview } from './edit-preview'
import type { PreviewSource } from './use-preview-source'

/** The photo with another edit, to be chosen. Without `edit` it is not known yet. */
export function EditTile({
  value,
  name,
  order,
  source,
  edit,
  waiting = false,
  disabled,
  isNameWhole = false,
  onAgain,
}: {
  value: string
  name: string
  order: number
  source: PreviewSource | undefined
  edit: PhotoEdit | undefined
  /** Whether it was chosen and is laid on as soon as it can be. */
  waiting?: boolean
  disabled: boolean
  /** Shows a name that is too long for one line on two. */
  isNameWhole?: boolean
  /** Hears when it is chosen though it is chosen already. */
  onAgain?: () => void
}) {
  const picture = cn(
    'aspect-square w-full rounded-lg ring-offset-2 ring-offset-background',
    'group-focus-visible:ring-3 group-focus-visible:ring-ring/60 group-data-checked:ring-2 group-data-checked:ring-primary',
  )
  return (
    <Radio.Root
      value={value}
      disabled={disabled}
      onClick={onAgain}
      style={{ order }}
      className="group flex min-w-0 cursor-pointer flex-col gap-1.5 outline-none data-disabled:cursor-default data-disabled:opacity-50"
    >
      <span className="relative">
        {edit ? <EditPreview source={source} edit={edit} className={picture} /> : <Skeleton className={picture} />}
        {waiting && (
          <span className="absolute inset-0 flex items-center justify-center rounded-lg bg-background/50">
            <Spinner aria-label={m.edit_look_fitting({ name })} />
          </span>
        )}
      </span>
      <span
        title={name}
        className={cn(
          'text-center text-xs text-muted-foreground group-data-checked:font-medium group-data-checked:text-foreground',
          // A little of the gap beside the tile is free for a word that is just wider.
          isNameWhole ? '-mx-1' : 'w-full truncate',
        )}
      >
        {name}
      </span>
    </Radio.Root>
  )
}
