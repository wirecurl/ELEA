import { useQuery } from '@tanstack/react-query'
import { PlusIcon } from 'lucide-react'
import { type FormEvent, useId, useState } from 'react'
import { toast } from 'sonner'

import { LoadError } from '@/components/load-error'
import { TextField } from '@/components/text-field'
import { Button } from '@/components/ui/button'
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
} from '@/components/ui/combobox'
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field, FieldError, FieldLabel } from '@/components/ui/field'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { albumsQuery } from '@/lib/api/endpoints'
import { nameError } from '@/lib/names'
import { useBatchedCommand } from '@/lib/commands/use-batched-command'
import { useCommand } from '@/lib/commands/use-command'
import { uuidv7 } from '@/lib/uuid'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

interface AlbumOption {
  value: string
  label: string
}

/** Adds assets to one of the user's albums, or to a new one, which `create` starts with. */
export function AddToAlbumDialog({
  open,
  create = false,
  onOpenChange,
  assetIds,
  onAdded,
}: {
  open: boolean
  create?: boolean
  onOpenChange: (open: boolean) => void
  assetIds: readonly string[]
  onAdded: () => void
}) {
  const command = useCommand()
  const adding = useBatchedCommand()
  const pending = command.isPending || adding.pending
  return (
    <Dialog open={open} onOpenChange={(next) => pending || onOpenChange(next)}>
      <DialogContent>
        {open && (
          <AlbumForm
            count={assetIds.length}
            create={create}
            pending={pending}
            onSubmit={async (target) => {
              const albumId = 'id' in target ? target.id : uuidv7()
              if (!('id' in target)) await command.mutateAsync({ type: 'createAlbum', albumId, name: target.name })
              const { done, failed } = await adding.send(assetIds, (batch) => ({
                type: 'addToAlbum',
                albumId,
                assetIds: batch,
              }))
              if (done.length > 0) {
                toast.success(
                  m.album_added({ count: assetIds.length, shown: formatCount(assetIds.length), album: target.name }),
                )
              }
              if (failed.length > 0) return
              onOpenChange(false)
              onAdded()
            }}
          />
        )}
      </DialogContent>
    </Dialog>
  )
}

type Target = { id: string; name: string } | { name: string }

function AlbumForm({
  count,
  create,
  pending,
  onSubmit,
}: {
  count: number
  create: boolean
  pending: boolean
  onSubmit: (target: Target) => Promise<void>
}) {
  const id = useId()
  const albums = useQuery(albumsQuery)
  const [chosen, setChosen] = useState<AlbumOption | null>(null)
  const [creating, setCreating] = useState(create)
  const [name, setName] = useState('')
  const [error, setError] = useState<string>()
  const options: AlbumOption[] = (albums.data ?? []).map((album) => ({ value: album.id, label: album.name }))

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    let target: Target
    if (creating) {
      const problem = nameError(name)
      setError(problem)
      if (problem !== undefined) return
      target = { name: name.trim() }
    } else {
      if (!chosen) {
        setError(m.album_choose_missing())
        return
      }
      target = { id: chosen.value, name: chosen.label }
    }
    // A refused command shows as a toast; the dialog stays open to try again.
    onSubmit(target).catch(() => undefined)
  }

  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-6">
      <DialogHeader>
        <DialogTitle>{m.album_add_title()}</DialogTitle>
        <DialogDescription>{m.timeline_count({ count, shown: formatCount(count) })}</DialogDescription>
      </DialogHeader>
      {albums.isError ? (
        <LoadError error={albums.error} onRetry={() => void albums.refetch()} />
      ) : albums.isPending ? (
        <Skeleton className="h-9" />
      ) : creating || options.length === 0 ? (
        <TextField
          label={m.album_new_name()}
          value={name}
          maxLength={200}
          autoFocus
          error={error}
          onChange={(event) => {
            setCreating(true)
            setName(event.target.value)
            setError(undefined)
          }}
        />
      ) : (
        <div className="flex flex-col gap-3">
          <Field data-invalid={error !== undefined}>
            <FieldLabel htmlFor={`${id}-album`}>{m.album_choose()}</FieldLabel>
            <Combobox
              items={options}
              value={chosen}
              onValueChange={(value: AlbumOption | null) => {
                setChosen(value)
                setError(undefined)
              }}
            >
              <ComboboxInput id={`${id}-album`} placeholder={m.album_search()} aria-invalid={error !== undefined} />
              <ComboboxContent>
                <ComboboxEmpty>{m.album_search_empty()}</ComboboxEmpty>
                <ComboboxList>
                  {(option: AlbumOption) => (
                    <ComboboxItem key={option.value} value={option}>
                      {option.label}
                    </ComboboxItem>
                  )}
                </ComboboxList>
              </ComboboxContent>
            </Combobox>
            {error !== undefined && <FieldError>{error}</FieldError>}
          </Field>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="self-start"
            onClick={() => {
              setCreating(true)
              setError(undefined)
            }}
          >
            <PlusIcon data-icon="inline-start" />
            {m.album_new()}
          </Button>
        </div>
      )}
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
        <Button type="submit" disabled={pending || albums.isPending || albums.isError}>
          {pending && <Spinner data-icon="inline-start" />}
          {creating || options.length === 0 ? m.album_create_and_add() : m.album_add()}
        </Button>
      </DialogFooter>
    </form>
  )
}
