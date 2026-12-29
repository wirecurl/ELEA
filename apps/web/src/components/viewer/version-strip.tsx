import { cn } from 'cn'
import { BookmarkMinusIcon, BookmarkPlusIcon, CheckIcon, PencilIcon, PlusIcon, XIcon } from 'lucide-react'
import { useEffect, useId, useRef } from 'react'

import { EntryContextMenu } from '@/components/entry-menus'
import { IconButton } from '@/components/icon-button'
import { EditPreview } from '@/components/photo-edit/edit-preview'
import type { PreviewSource } from '@/components/photo-edit/use-preview-source'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import type { EntryGroups } from '@/lib/entries'
import { type ShownState, stateName } from '@/lib/versions'
import { m } from '@/paraglide/messages'

import { GLASS } from './toolbar-button'

/** What a photo can show, as small pictures to look at one after the other, and what can be done with them. */
export function VersionStrip({
  states,
  picked,
  source,
  shared,
  pending,
  onPick,
  onChoose,
  onKeep,
  onRename,
  onDrop,
  onClose,
}: {
  states: readonly ShownState[]
  /** The one that is looked at. */
  picked: ShownState
  source: PreviewSource | undefined
  /** Whether others see what is chosen. */
  shared: boolean
  /** Whether a choice is on its way. */
  pending: boolean
  onPick: (state: ShownState) => void
  /** Shows the one that is looked at everywhere. */
  onChoose: () => void
  onKeep: (state: ShownState) => void
  onRename: (name: string) => void
  onDrop: (state: ShownState & { name: string }) => void
  onClose: () => void
}) {
  const heading = useId()
  const strip = useRef<HTMLDivElement>(null)
  const unnamed = states.find(({ name, isCurrent, isOriginal }) => isCurrent && !isOriginal && name === undefined)
  const focusPicked = () => strip.current?.querySelector<HTMLElement>('[aria-pressed="true"]')?.focus()
  useEffect(focusPicked, [])

  const menuOf = (state: ShownState): EntryGroups => {
    const { name } = state
    if (state.isOriginal) return []
    if (name === undefined) {
      return [[{ key: 'keep', label: m.version_keep(), icon: BookmarkPlusIcon, run: () => onKeep(state) }]]
    }
    return [
      [
        { key: 'rename', label: m.version_rename(), icon: PencilIcon, run: () => onRename(name) },
        { key: 'drop', label: m.version_drop(), icon: BookmarkMinusIcon, run: () => onDrop({ ...state, name }) },
      ],
    ]
  }

  return (
    <section
      aria-labelledby={heading}
      data-stays
      className={cn(GLASS, 'flex max-w-full min-w-0 flex-col gap-1 rounded-2xl p-2')}
    >
      <div className="flex min-h-9 items-center gap-1 pl-1.5">
        <h2 id={heading} className="mr-auto min-w-0 truncate pr-2 text-sm font-semibold">
          {m.versions()}
        </h2>
        {!(picked.isCurrent && !pending) && (
          <Button
            size="sm"
            disabled={pending}
            onClick={() => {
              // It goes once that is done, and the focus with it.
              focusPicked()
              onChoose()
            }}
          >
            {pending && <Spinner data-icon="inline-start" />}
            {m.versions_show()}
          </Button>
        )}
        {unnamed && (
          <IconButton label={m.version_keep()} className="rounded-full" onClick={() => onKeep(unnamed)}>
            <PlusIcon />
          </IconButton>
        )}
        <IconButton label={m.ui_close()} className="rounded-full" onClick={onClose}>
          <XIcon />
        </IconButton>
      </div>
      <ToggleGroup
        ref={strip}
        data-strip
        aria-labelledby={heading}
        value={[picked.key]}
        onValueChange={(value) => {
          const next = states.find(({ key }) => key === value[0])
          if (next && !pending) onPick(next)
        }}
        spacing={1}
        className="max-w-full items-start overflow-x-auto p-0.5"
      >
        {states.map((state) => {
          const name = stateName(state)
          return (
            <EntryContextMenu
              key={state.key}
              groups={menuOf(state)}
              render={
                <ToggleGroupItem
                  value={state.key}
                  // The arrow keys move the focus along the strip; what is looked at follows it.
                  onFocus={({ currentTarget }) => {
                    if (state !== picked && !pending && currentTarget.matches(':focus-visible')) onPick(state)
                  }}
                  aria-label={state.isCurrent && state !== unnamed ? m.versions_current({ name }) : name}
                  className="group h-auto w-20 flex-col gap-1 rounded-xl p-1 text-xs font-normal opacity-80 aria-pressed:font-medium aria-pressed:opacity-100"
                />
              }
            >
              <span className="relative w-full">
                <EditPreview
                  source={source}
                  edit={state.edit}
                  className="block h-14 w-full rounded-lg group-aria-pressed:ring-2 group-aria-pressed:ring-primary"
                />
                {state.isCurrent && (
                  <span className="absolute right-1 bottom-1 flex size-4 items-center justify-center rounded-full bg-primary text-primary-foreground shadow">
                    <CheckIcon className="size-3" />
                  </span>
                )}
              </span>
              <span className="line-clamp-2 w-full text-center text-balance wrap-anywhere whitespace-normal">
                {name}
              </span>
            </EntryContextMenu>
          )
        })}
      </ToggleGroup>
      {shared && <p className="px-1.5 text-center text-xs text-pretty text-muted-foreground">{m.versions_shared()}</p>}
    </section>
  )
}
