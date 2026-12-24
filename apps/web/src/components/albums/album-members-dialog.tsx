import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { XIcon } from 'lucide-react'
import { type FormEvent, useId, useState } from 'react'
import { toast } from 'sonner'

import { SmartSharingAlert } from '@/components/albums/smart-sharing-alert'
import { useSharingBlocked } from '@/components/albums/use-sharing-blocked'
import { type Confirmation, ConfirmDialog } from '@/components/confirm-dialog'
import { IconButton } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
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
import { Empty, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { Field, FieldContent, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemTitle } from '@/components/ui/item'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import {
  albumSharingQuery,
  allowAlbumDownloads,
  putAlbumMember,
  removeAlbumMember,
  userNamesQuery,
} from '@/lib/api/endpoints'
import type { Album, AlbumMember, AlbumMemberRole, AlbumMemberUpdate, AlbumSharing } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

const roles = (): { value: AlbumMemberRole; label: string }[] => [
  { value: 'viewer', label: m.sharing_role_viewer() },
  { value: 'contributor', label: m.sharing_role_contributor() },
]

/** Whom an album is shared with: the owner adds, changes and takes out people, the others see who is in it. */
export function AlbumMembersDialog({
  album,
  open,
  onOpenChange,
}: {
  album: Album
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  const owned = album.role === 'owner'
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>
            {owned ? m.sharing_title({ album: album.name }) : m.sharing_members_title({ album: album.name })}
          </DialogTitle>
          {owned && <DialogDescription>{m.sharing_description()}</DialogDescription>}
        </DialogHeader>
        {open && <Sharing album={album} owned={owned} />}
        <DialogFooter>
          <DialogClose render={<Button variant="outline" />}>{m.ui_close()}</DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function Sharing({ album, owned }: { album: Album; owned: boolean }) {
  const sharing = useQuery(albumSharingQuery(album.id))
  if (sharing.isPending) return <Skeleton role="status" aria-label={m.ui_loading()} className="h-32" />
  if (sharing.isError) return <LoadError error={sharing.error} onRetry={() => void sharing.refetch()} />
  return owned ? <Manage album={album} sharing={sharing.data} /> : <Members sharing={sharing.data} />
}

const contributed = ({ assetCount }: AlbumMember) =>
  assetCount > 0 && m.sharing_contributed({ count: assetCount, shown: formatCount(assetCount) })

function Members({ sharing }: { sharing: AlbumSharing }) {
  return (
    <>
      <ItemGroup>
        <Item role="listitem" variant="outline" size="sm">
          <ItemContent>
            <ItemTitle>{sharing.owner.name}</ItemTitle>
            <ItemDescription>{m.sharing_owner()}</ItemDescription>
          </ItemContent>
        </Item>
        {sharing.members.map((member) => (
          <Item key={member.user.id} role="listitem" variant="outline" size="sm">
            <ItemContent>
              <ItemTitle>{member.user.name}</ItemTitle>
              <ItemDescription>
                {[roles().find(({ value }) => value === member.role)?.label, contributed(member)]
                  .filter(Boolean)
                  .join(' · ')}
              </ItemDescription>
            </ItemContent>
          </Item>
        ))}
      </ItemGroup>
      <p className="text-sm text-muted-foreground">
        {sharing.allowDownloads ? m.sharing_downloads_on() : m.sharing_downloads_off()}
      </p>
    </>
  )
}

/** Changes how an album is shared, one change at a time, and shows what the server answers. */
function useSharingChange(album: Album) {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (change: () => Promise<AlbumSharing | void>) => change(),
    onSuccess: (sharing) => {
      if (sharing) queryClient.setQueryData(albumSharingQuery(album.id).queryKey, sharing)
    },
    onError: toastError,
    onSettled: () => queryClient.invalidateQueries({ queryKey: ['albums'] }),
  })
}

function Manage({ album, sharing }: { album: Album; sharing: AlbumSharing }) {
  const id = useId()
  const change = useSharingChange(album)
  const [removing, setRemoving] = useState<{ open: boolean; member?: AlbumMember }>({ open: false })
  const { members } = sharing
  const blocked = useSharingBlocked(album)

  return (
    <div className="flex flex-col gap-6">
      {album.smart && <SmartSharingAlert blocked={blocked} />}
      {!blocked && <AddMember album={album} sharing={sharing} />}
      {members.length === 0 ? (
        <Empty className="border border-dashed p-6">
          <EmptyHeader>
            <EmptyTitle className="text-sm font-normal text-muted-foreground">{m.sharing_empty()}</EmptyTitle>
          </EmptyHeader>
        </Empty>
      ) : (
        <ItemGroup>
          {members.map((member) => {
            const { id: userId, name } = member.user
            return (
              <Item key={userId} role="listitem" variant="outline" size="sm" className="flex-wrap">
                <ItemContent className="min-w-32">
                  <ItemTitle className="w-full truncate">{name}</ItemTitle>
                  {member.assetCount > 0 && <ItemDescription>{contributed(member)}</ItemDescription>}
                </ItemContent>
                <ItemActions className="flex-wrap">
                  {/* Others only look at a smart album, as it fills itself. */}
                  {!album.smart && (
                    <RoleSelect
                      label={m.sharing_role({ name })}
                      role={member.role}
                      disabled={change.isPending}
                      onChange={(role) => change.mutate(() => putAlbumMember(album.id, userId, { role }))}
                    />
                  )}
                  <IconButton
                    label={m.sharing_remove_label({ name })}
                    onClick={() => setRemoving({ open: true, member })}
                  >
                    <XIcon />
                  </IconButton>
                </ItemActions>
              </Item>
            )
          })}
        </ItemGroup>
      )}
      <Field orientation="horizontal">
        <Switch
          id={`${id}-downloads`}
          checked={sharing.allowDownloads}
          disabled={change.isPending}
          onCheckedChange={(allowed) => change.mutate(() => allowAlbumDownloads(album.id, allowed))}
        />
        <FieldContent>
          <FieldLabel htmlFor={`${id}-downloads`}>{m.sharing_downloads()}</FieldLabel>
          <FieldDescription>
            {album.smart ? m.smart_downloads_description() : m.sharing_downloads_description()}
          </FieldDescription>
        </FieldContent>
      </Field>
      <ConfirmDialog
        open={removing.open}
        onOpenChange={(open) => setRemoving((current) => ({ ...current, open }))}
        confirmation={removing.member && removal(removing.member)}
        pending={change.isPending}
        onConfirm={() => {
          const { member } = removing
          if (!member) return
          change.mutate(() => removeAlbumMember(album.id, member.user.id), {
            onSuccess: () => toast.success(m.sharing_removed({ name: member.user.name })),
            onSettled: () => setRemoving((current) => ({ ...current, open: false })),
          })
        }}
      />
    </div>
  )
}

const removal = ({ user: { name }, assetCount }: AlbumMember): Confirmation => ({
  title: m.sharing_remove_title({ name }),
  description: [
    m.sharing_remove_description({ name }),
    assetCount > 0 && m.sharing_remove_contributed({ count: assetCount, shown: formatCount(assetCount) }),
  ]
    .filter(Boolean)
    .join(' '),
  confirm: m.sharing_remove(),
  destructive: true,
})

function RoleSelect({
  label,
  role,
  disabled,
  onChange,
}: {
  label: string
  role: AlbumMemberRole
  disabled?: boolean
  onChange: (role: AlbumMemberRole) => void
}) {
  const items = roles()
  return (
    <Select items={items} value={role} disabled={disabled} onValueChange={(next) => next !== null && onChange(next)}>
      <SelectTrigger size="sm" aria-label={label}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {items.map(({ value, label }) => (
          <SelectItem key={value} value={value}>
            {label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  )
}

interface UserOption {
  value: string
  label: string
}

/** Shares the album with one of the users who do not have it yet. */
function AddMember({ album, sharing }: { album: Album; sharing: AlbumSharing }) {
  const id = useId()
  const users = useQuery(userNamesQuery)
  const add = useSharingChange(album)
  const [chosen, setChosen] = useState<UserOption | null>(null)
  const [role, setRole] = useState<AlbumMemberRole>('viewer')
  const [error, setError] = useState<string>()
  const [asked, setAsked] = useState<{ open: boolean; name: string }>({ open: false, name: '' })
  const having = new Set([sharing.owner.id, ...sharing.members.map(({ user }) => user.id)])
  const options: UserOption[] = (users.data ?? [])
    .filter((user) => !having.has(user.id))
    .map((user) => ({ value: user.id, label: user.name }))

  const put = (user: UserOption, member: AlbumMemberUpdate) =>
    add.mutate(() => putAlbumMember(album.id, user.value, member), {
      onSuccess: () => {
        toast.success(m.sharing_added({ album: album.name, name: user.label }))
        setChosen(null)
      },
      onSettled: () => setAsked((current) => ({ ...current, open: false })),
    })
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    if (!chosen) {
      setError(m.sharing_add_missing())
      return
    }
    if (album.smart) setAsked({ open: true, name: chosen.label })
    else put(chosen, { role })
  }

  if (users.isError) return <LoadError error={users.error} onRetry={() => void users.refetch()} />
  if (users.isPending) return <Skeleton className="h-16" />
  if (options.length === 0) return <p className="text-sm text-muted-foreground">{m.sharing_add_nobody()}</p>
  return (
    <form noValidate onSubmit={submit}>
      <Field data-invalid={error !== undefined}>
        <FieldLabel htmlFor={`${id}-user`}>{m.sharing_add_label()}</FieldLabel>
        <div className="flex flex-wrap items-center gap-2">
          <Combobox
            items={options}
            value={chosen}
            onValueChange={(value: UserOption | null) => {
              setChosen(value)
              setError(undefined)
            }}
          >
            <ComboboxInput
              id={`${id}-user`}
              className="min-w-40 flex-1"
              placeholder={m.sharing_add_search()}
              aria-invalid={error !== undefined}
              aria-describedby={error === undefined ? undefined : `${id}-error`}
            />
            <ComboboxContent>
              <ComboboxEmpty>{m.shared_invite_search_empty()}</ComboboxEmpty>
              <ComboboxList>
                {(option: UserOption) => (
                  <ComboboxItem key={option.value} value={option}>
                    {option.label}
                  </ComboboxItem>
                )}
              </ComboboxList>
            </ComboboxContent>
          </Combobox>
          {!album.smart && <RoleSelect label={m.sharing_role_new()} role={role} onChange={setRole} />}
          <Button type="submit" disabled={add.isPending}>
            {add.isPending && <Spinner data-icon="inline-start" />}
            {m.sharing_add()}
          </Button>
        </div>
        {error !== undefined && <FieldError id={`${id}-error`}>{error}</FieldError>}
      </Field>
      <ConfirmDialog
        open={asked.open}
        onOpenChange={(open) => setAsked((current) => ({ ...current, open }))}
        confirmation={{
          title: m.smart_confirm_title(),
          description: m.smart_confirm_member({ name: asked.name }),
          confirm: m.sharing_add(),
        }}
        pending={add.isPending}
        onConfirm={() => chosen && put(chosen, { role: 'viewer', acceptsFuturePhotos: true })}
      />
    </form>
  )
}
