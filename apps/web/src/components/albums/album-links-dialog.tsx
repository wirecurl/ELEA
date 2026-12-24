import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  CheckIcon,
  CircleAlertIcon,
  ClockAlertIcon,
  CopyIcon,
  InfoIcon,
  LinkIcon,
  PencilIcon,
  PlusIcon,
  UnlinkIcon,
} from 'lucide-react'
import { type FormEvent, type ReactNode, useId, useState } from 'react'
import { toast } from 'sonner'

import { GuestsDisabled, LinkAccessField } from '@/components/albums/link-access-field'
import { SmartSharingAlert } from '@/components/albums/smart-sharing-alert'
import { useSharingBlocked } from '@/components/albums/use-sharing-blocked'
import { ConfirmDialog } from '@/components/confirm-dialog'
import { DatePicker } from '@/components/date-picker'
import { EntryContextMenu } from '@/components/entry-menus'
import { LoadError } from '@/components/load-error'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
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
import { Field, FieldContent, FieldDescription, FieldError, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import {
  createRequest,
  draftOf,
  expiryState,
  type LinkDraft,
  type LinkErrors,
  linkUrl,
  localDay,
  updateRequest,
} from '@/lib/album-links'
import { isApiError } from '@/lib/api/client'
import { albumLinksQuery, createAlbumLink, revokeAlbumLink, updateAlbumLink } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { Album, AlbumLink, AlbumLinkCreate, AlbumLinkCreated, AlbumLinkUpdate } from '@/lib/api/schema.gen'
import { formatDate } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

type View = { name: 'list' } | { name: 'form'; link?: AlbumLink } | { name: 'created'; created: AlbumLinkCreated }

/** The links that show an album to people without an account: listing, creating, changing and revoking them. */
export function AlbumLinksDialog({
  album,
  open,
  onOpenChange,
}: {
  album: Album
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  const queryClient = useQueryClient()
  const [view, setView] = useState<View>({ name: 'list' })
  const [asked, setAsked] = useState<{ open: boolean; body?: AlbumLinkCreate }>({ open: false })
  const refresh = () => queryClient.invalidateQueries({ queryKey: albumLinksQuery(album.id).queryKey })

  const create = useMutation({
    mutationFn: (body: AlbumLinkCreate) => createAlbumLink(album.id, body),
    onSuccess: async (created) => {
      setView({ name: 'created', created })
      await refresh()
    },
    onSettled: () => setAsked((current) => ({ ...current, open: false })),
  })
  const update = useMutation({
    mutationFn: ({ link, body }: { link: AlbumLink; body: AlbumLinkUpdate }) =>
      updateAlbumLink(album.id, link.id, body),
    onSuccess: () => {
      toast.success(m.link_saved())
      setView({ name: 'list' })
    },
    onSettled: refresh,
  })
  const resetErrors = () => {
    create.reset()
    update.reset()
  }
  const pending = create.isPending || update.isPending
  const formError = create.error ?? update.error

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => pending || onOpenChange(next)}
      onOpenChangeComplete={(isOpen) => {
        if (isOpen) return
        setView({ name: 'list' })
        resetErrors()
      }}
    >
      <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-lg">
        {view.name === 'list' && (
          <LinkList
            album={album}
            onCreate={() => {
              resetErrors()
              setView({ name: 'form' })
            }}
            onEdit={(link) => {
              resetErrors()
              setView({ name: 'form', link })
            }}
          />
        )}
        {view.name === 'form' && (
          <LinkForm
            key={view.link?.id ?? 'new'}
            link={view.link}
            smart={album.smart}
            pending={pending}
            error={formError ? formErrorText(formError) : undefined}
            onBack={() => setView({ name: 'list' })}
            onCreate={(body) => {
              if (album.smart) setAsked({ open: true, body })
              else create.mutate(body)
            }}
            onUpdate={(link, body) => {
              if (Object.keys(body).length === 0) setView({ name: 'list' })
              else update.mutate({ link, body })
            }}
          />
        )}
        {view.name === 'created' && <CreatedLink created={view.created} onDone={() => setView({ name: 'list' })} />}
        <ConfirmDialog
          open={asked.open}
          onOpenChange={(open) => setAsked((current) => ({ ...current, open }))}
          confirmation={{
            title: m.smart_confirm_title(),
            description: m.smart_confirm_link(),
            confirm: m.link_create(),
          }}
          pending={create.isPending}
          onConfirm={() => asked.body && create.mutate({ ...asked.body, acceptsFuturePhotos: true })}
        />
      </DialogContent>
    </Dialog>
  )
}

const formErrorText = (error: Error) => (isApiError(error, 'link_not_found') ? m.link_gone() : errorMessage(error))

function LinkList({
  album,
  onCreate,
  onEdit,
}: {
  album: Album
  onCreate: () => void
  onEdit: (link: AlbumLink) => void
}) {
  const queryClient = useQueryClient()
  const links = useQuery(albumLinksQuery(album.id))
  const [target, setTarget] = useState<AlbumLink>()
  const [confirming, setConfirming] = useState(false)
  const [now] = useState(() => new Date())
  const blocked = useSharingBlocked(album)

  const revoke = useMutation({
    mutationFn: (link: AlbumLink) => revokeAlbumLink(album.id, link.id),
    onSuccess: () => toast.success(m.link_revoked()),
    onError: (error) => {
      if (isApiError(error, 'link_not_found')) toast.info(m.link_gone())
      else toastError(error)
    },
    onSettled: async () => {
      setConfirming(false)
      await queryClient.invalidateQueries({ queryKey: albumLinksQuery(album.id).queryKey })
    },
  })

  let content
  if (links.isPending) {
    content = <Skeleton role="status" aria-label={m.ui_loading()} className="h-18" />
  } else if (links.isError) {
    content = <LoadError error={links.error} onRetry={() => void links.refetch()} />
  } else if (links.data.length === 0) {
    content = (
      <Empty className="border border-dashed p-6">
        <EmptyHeader>
          <EmptyTitle className="text-sm font-normal text-muted-foreground">{m.links_empty()}</EmptyTitle>
        </EmptyHeader>
      </Empty>
    )
  } else {
    content = (
      <ItemGroup className="max-h-[50vh] overflow-y-auto">
        {links.data.map((link) => {
          const name = link.label ?? m.link_unnamed({ date: formatDate(link.createdAt) })
          const soon = expiryState(link, now) === 'soon'
          const revokeLink = () => {
            setTarget(link)
            setConfirming(true)
          }
          return (
            <EntryContextMenu
              key={link.id}
              groups={[
                [{ key: 'edit', label: m.link_edit(), icon: PencilIcon, run: () => onEdit(link) }],
                [{ key: 'revoke', label: m.link_revoke(), icon: UnlinkIcon, destructive: true, run: revokeLink }],
              ]}
              render={<Item role="listitem" variant="outline" size="sm" className="flex-wrap" />}
            >
              <ItemMedia variant="icon">
                <LinkIcon />
              </ItemMedia>
              <ItemContent className="min-w-48">
                <ItemTitle className="w-full truncate">{name}</ItemTitle>
                <ItemDescription className="line-clamp-none">
                  {m.link_created({ date: formatDate(link.createdAt) })} · {expiry(link, now)}
                </ItemDescription>
                {(soon || link.hasPassword || link.allowDownloads || link.access !== 'view') && (
                  <div className="flex flex-wrap gap-1 pt-1">
                    {soon && (
                      <Badge variant="outline">
                        <ClockAlertIcon data-icon="inline-start" />
                        {m.link_expires_soon()}
                      </Badge>
                    )}
                    {link.access !== 'view' && (
                      <Badge variant="secondary">{link.access === 'add' ? m.link_only_adds() : m.link_adds()}</Badge>
                    )}
                    {link.hasPassword && <Badge variant="secondary">{m.link_has_password()}</Badge>}
                    {link.allowDownloads && link.access !== 'add' && (
                      <Badge variant="secondary">{m.link_has_downloads()}</Badge>
                    )}
                  </div>
                )}
              </ItemContent>
              <ItemActions>
                <Button
                  variant="outline"
                  size="sm"
                  aria-label={m.link_edit_label({ link: name })}
                  onClick={() => onEdit(link)}
                >
                  {m.link_edit()}
                </Button>
                <Button
                  variant="outline"
                  size="sm"
                  aria-label={m.link_revoke_label({ link: name })}
                  onClick={revokeLink}
                >
                  {m.link_revoke()}
                </Button>
              </ItemActions>
            </EntryContextMenu>
          )
        })}
      </ItemGroup>
    )
  }

  return (
    <>
      <DialogHeader>
        <DialogTitle>{m.links_title({ album: album.name })}</DialogTitle>
        <DialogDescription>
          {m.links_description()} {m.links_edited()} {album.memberCount > 0 && !album.smart && m.links_shared()}
        </DialogDescription>
      </DialogHeader>
      {album.smart && <SmartSharingAlert blocked={blocked} />}
      {links.data?.some((link) => link.access !== 'view') && <GuestsDisabled />}
      {content}
      <DialogFooter>
        <DialogClose render={<Button variant="outline" />}>{m.ui_close()}</DialogClose>
        {!blocked && (
          <Button onClick={onCreate}>
            <PlusIcon data-icon="inline-start" />
            {m.link_new()}
          </Button>
        )}
      </DialogFooter>
      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        pending={revoke.isPending}
        onConfirm={() => target && revoke.mutate(target)}
        confirmation={{
          title: m.link_revoke_title(),
          description: m.link_revoke_description(),
          confirm: m.link_revoke(),
          destructive: true,
        }}
      />
    </>
  )
}

function expiry(link: AlbumLink, now: Date): string {
  if (!link.expiresAt) return m.link_never_expires()
  const date = formatDate(link.expiresAt)
  return expiryState(link, now) === 'expired' ? m.link_expired({ date }) : m.link_expires({ date })
}

function LinkForm({
  link,
  smart,
  pending,
  error,
  onBack,
  onCreate,
  onUpdate,
}: {
  /** Absent for a new link. */
  link: AlbumLink | undefined
  /** Nobody adds to an album that fills itself. */
  smart: boolean
  pending: boolean
  error: string | undefined
  onBack: () => void
  onCreate: (body: AlbumLinkCreate) => void
  onUpdate: (link: AlbumLink, body: AlbumLinkUpdate) => void
}) {
  const id = useId()
  const [now] = useState(() => new Date())
  const [draft, setDraft] = useState<LinkDraft>(() => draftOf(link, now))
  const [errors, setErrors] = useState<LinkErrors>({})
  const change = (next: Partial<LinkDraft>) => setDraft((current) => ({ ...current, ...next }))
  const keepsPassword = link?.hasPassword === true
  const hasEnded =
    link?.expiresAt != null &&
    expiryState(link, now) === 'expired' &&
    draft.expiryDay === localDay(new Date(link.expiresAt))
  const expiryHint = () => {
    if (!link) return m.link_expiry_suggested()
    return hasEnded ? m.link_expiry_over() : m.link_expiry_description()
  }

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const today = localDay(new Date())
    if (link) {
      const result = updateRequest(draft, link, today)
      setErrors(result.errors ?? {})
      if (result.request) onUpdate(link, result.request)
    } else {
      const result = createRequest(draft, today)
      setErrors(result.errors ?? {})
      if (result.request) onCreate(result.request)
    }
  }

  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-6">
      <DialogHeader>
        <DialogTitle>{link ? m.link_edit_title() : m.link_new_title()}</DialogTitle>
      </DialogHeader>
      {error !== undefined && (
        <Alert variant="destructive">
          <CircleAlertIcon />
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      )}
      <FieldGroup>
        <Field data-invalid={errors.label !== undefined}>
          <FieldLabel htmlFor={`${id}-label`}>{m.link_label()}</FieldLabel>
          <Input
            id={`${id}-label`}
            value={draft.label}
            autoComplete="off"
            aria-invalid={errors.label !== undefined}
            onChange={(event) => change({ label: event.target.value })}
          />
          {errors.label === undefined ? (
            <FieldDescription>{m.link_label_description()}</FieldDescription>
          ) : (
            <FieldError>{errors.label}</FieldError>
          )}
        </Field>
        {!smart && (
          <LinkAccessField access={draft.access} saved={link?.access} onChange={(access) => change({ access })} />
        )}
        <Toggle
          id={`${id}-expires`}
          label={m.link_expires_toggle()}
          checked={draft.expires}
          onChange={(expires) => change({ expires })}
        >
          {draft.expires && (
            <ExpiryPicker
              id={`${id}-expiry`}
              day={draft.expiryDay}
              hint={expiryHint()}
              error={errors.expiryDay}
              onChange={(expiryDay) => change({ expiryDay })}
            />
          )}
        </Toggle>
        <Toggle
          id={`${id}-protect`}
          label={m.link_password_toggle()}
          checked={draft.protect}
          onChange={(protect) => change({ protect, password: '' })}
        >
          {draft.protect && (
            <Field data-invalid={errors.password !== undefined}>
              <FieldLabel htmlFor={`${id}-password`} className="sr-only">
                {m.link_password()}
              </FieldLabel>
              <Input
                id={`${id}-password`}
                type="password"
                autoComplete="new-password"
                value={draft.password}
                placeholder={keepsPassword ? m.link_password_keep() : undefined}
                aria-invalid={errors.password !== undefined}
                onChange={(event) => change({ password: event.target.value })}
              />
              {errors.password === undefined ? (
                <FieldDescription>
                  {keepsPassword ? m.link_password_keep_description() : m.link_password_description()}
                </FieldDescription>
              ) : (
                <FieldError>{errors.password}</FieldError>
              )}
            </Field>
          )}
        </Toggle>
        {draft.access !== 'add' && (
          <Toggle
            id={`${id}-downloads`}
            label={m.link_downloads_toggle()}
            description={m.link_downloads_description()}
            checked={draft.allowDownloads}
            onChange={(allowDownloads) => change({ allowDownloads })}
          />
        )}
      </FieldGroup>
      <DialogFooter>
        <Button variant="outline" disabled={pending} onClick={onBack}>
          {m.link_back()}
        </Button>
        <Button type="submit" disabled={pending}>
          {pending && <Spinner data-icon="inline-start" />}
          {link ? m.ui_save() : m.link_create()}
        </Button>
      </DialogFooter>
    </form>
  )
}

function Toggle({
  id,
  label,
  description,
  checked,
  onChange,
  children,
}: {
  id: string
  label: string
  description?: string
  checked: boolean
  onChange: (checked: boolean) => void
  children?: ReactNode
}) {
  return (
    <div className="flex flex-col gap-3">
      <Field orientation="horizontal">
        <Switch id={id} checked={checked} onCheckedChange={onChange} />
        <FieldContent>
          <FieldLabel htmlFor={id}>{label}</FieldLabel>
          {description !== undefined && <FieldDescription>{description}</FieldDescription>}
        </FieldContent>
      </Field>
      {children}
    </div>
  )
}

function ExpiryPicker({
  id,
  day,
  hint,
  error,
  onChange,
}: {
  id: string
  day: string
  hint: string
  error: string | undefined
  onChange: (day: string) => void
}) {
  const [today] = useState(() => new Date())
  return (
    <Field data-invalid={error !== undefined}>
      <FieldLabel id={`${id}-label`} htmlFor={id} className="sr-only">
        {m.link_expiry()}
      </FieldLabel>
      <DatePicker
        id={id}
        labelId={`${id}-label`}
        day={day}
        earliest={today}
        invalid={error !== undefined}
        describedBy={`${id}-hint`}
        className="w-60 justify-start font-normal"
        onChange={onChange}
      />
      {error === undefined ? (
        <FieldDescription id={`${id}-hint`}>{hint}</FieldDescription>
      ) : (
        <FieldError id={`${id}-hint`}>{error}</FieldError>
      )}
    </Field>
  )
}

function CreatedLink({ created, onDone }: { created: AlbumLinkCreated; onDone: () => void }) {
  const id = useId()
  const [copied, setCopied] = useState(false)
  const url = linkUrl(created.token, created.url)

  const copy = () =>
    navigator.clipboard.writeText(url).then(
      () => setCopied(true),
      () => toast.error(m.invitation_copy_failed()),
    )

  return (
    <>
      <DialogHeader>
        <DialogTitle>{m.link_created_title()}</DialogTitle>
      </DialogHeader>
      <Alert>
        <InfoIcon />
        <AlertDescription>{m.link_created_once()}</AlertDescription>
      </Alert>
      <Field>
        <FieldLabel htmlFor={id}>{m.link_url()}</FieldLabel>
        <div className="flex gap-2">
          <Input id={id} value={url} readOnly onFocus={(event) => event.target.select()} />
          <Button variant="secondary" onClick={() => void copy()}>
            {copied ? <CheckIcon data-icon="inline-start" /> : <CopyIcon data-icon="inline-start" />}
            {copied ? m.invitation_copied() : m.invitation_copy()}
          </Button>
        </div>
      </Field>
      <DialogFooter>
        <Button onClick={onDone}>{m.invitation_done()}</Button>
      </DialogFooter>
    </>
  )
}
