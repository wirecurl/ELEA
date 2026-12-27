import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { CircleAlertIcon, CircleCheckIcon, DownloadIcon, FileArchiveIcon, LockIcon } from 'lucide-react'
import { cn } from 'cn'
import { type ReactNode, useId, useState } from 'react'

import { ConfirmIdentityDialog } from '@/components/account/confirm-identity-dialog'
import { ConfirmDialog } from '@/components/confirm-dialog'
import { useIdleLock } from '@/components/hidden/use-idle-lock'
import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button, buttonVariants } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { Field, FieldContent, FieldDescription, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import {
  createExport,
  deleteExport,
  exportPartUrl,
  exportsQuery,
  isUnlocked,
  librariesQuery,
} from '@/lib/api/endpoints'
import { isApiError } from '@/lib/api/client'
import { codeMessage } from '@/lib/api/errors'
import type { Export, ExportPart, Library } from '@/lib/api/schema.gen'
import { forgetExports, lockExports } from '@/lib/hidden-area'
import { formatBytes, formatCount, formatDate, formatDay, formatDayRange } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

const GB = 1_000_000_000
const PART_SIZES = [2 * GB, 10 * GB, 50 * GB]

const libraryName = (library: Library) =>
  library.kind === 'shared' ? (library.name ?? m.library_shared()) : m.library_personal()

/** Taking a whole library along: preparing it, and downloading its parts. */
export function ExportSection({ username }: { username: string }) {
  const libraries = useQuery(librariesQuery)
  const exports = useQuery(exportsQuery)
  const queryClient = useQueryClient()
  useIdleLock(
    exports.data?.some(isUnlocked) ?? false,
    () => lockExports(queryClient),
    () => void forgetExports(queryClient),
  )
  return (
    <Section title={m.export_title()} description={m.export_description()}>
      {libraries.isPending || exports.isPending ? (
        <Skeleton className="h-48" />
      ) : libraries.isError || exports.isError ? (
        <LoadError
          error={libraries.error ?? exports.error}
          onRetry={() => {
            void libraries.refetch()
            void exports.refetch()
          }}
        />
      ) : (
        <>
          <PrepareCard libraries={libraries.data} exports={exports.data} username={username} />
          {exports.data.map((item) => {
            const library = libraries.data.find(({ id }) => id === item.libraryId)
            // Who left the shared library meanwhile can no longer fetch it.
            return library && <ExportCard key={item.id} item={item} name={libraryName(library)} username={username} />
          })}
        </>
      )}
    </Section>
  )
}

function PrepareCard({ libraries, exports, username }: { libraries: Library[]; exports: Export[]; username: string }) {
  const id = useId()
  const queryClient = useQueryClient()
  const [libraryId, setLibraryId] = useState(libraries[0]?.id)
  const [partBytes, setPartBytes] = useState(10 * GB)
  const [includeHidden, setIncludeHidden] = useState(false)
  const [confirming, setConfirming] = useState(false)
  const items = libraries.map((library) => ({ value: library.id, label: libraryName(library) }))
  const sizes = PART_SIZES.map((size) => ({ value: size, label: formatBytes(size) }))
  const preparing = exports.some(({ state }) => state === 'preparing')
  const replaces = exports.some((item) => item.state === 'ready' && item.libraryId === libraryId)

  const prepare = useMutation({
    mutationFn: (library: string) => createExport({ libraryId: library, partBytes, includeHidden }),
    onError: (error) => {
      if (isApiError(error, 'confirmation_required')) setConfirming(true)
      else toastError(error)
    },
    onSettled: () => queryClient.invalidateQueries({ queryKey: exportsQuery.queryKey }),
  })

  return (
    <Card>
      <CardContent className="flex flex-col gap-6">
        <ul className="flex list-disc flex-col gap-1 pl-5 text-sm">
          <li>{m.export_holds_originals()}</li>
          <li>{m.export_holds_edits()}</li>
          <li>{m.export_holds_details()}</li>
          <li>{m.export_holds_not()}</li>
        </ul>
        <FieldGroup className="sm:flex-row">
          {items.length > 1 && (
            <Field>
              <FieldLabel htmlFor={`${id}-library`}>{m.scope_label()}</FieldLabel>
              <Select
                items={items}
                value={libraryId ?? null}
                onValueChange={(value) => value !== null && setLibraryId(value)}
              >
                <SelectTrigger id={`${id}-library`} className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {items.map((item) => (
                    <SelectItem key={item.value} value={item.value}>
                      {item.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
          )}
          <Field>
            <FieldLabel htmlFor={`${id}-size`}>{m.export_part_size()}</FieldLabel>
            <Select items={sizes} value={partBytes} onValueChange={(value) => value !== null && setPartBytes(value)}>
              <SelectTrigger id={`${id}-size`} className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {sizes.map((size) => (
                  <SelectItem key={size.value} value={size.value}>
                    {size.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <FieldDescription>{m.export_part_size_hint()}</FieldDescription>
          </Field>
        </FieldGroup>
        <Field orientation="horizontal">
          <Checkbox id={`${id}-hidden`} checked={includeHidden} onCheckedChange={setIncludeHidden} />
          <FieldContent>
            <FieldLabel htmlFor={`${id}-hidden`}>{m.export_include_hidden()}</FieldLabel>
            <FieldDescription>{m.export_include_hidden_hint()}</FieldDescription>
          </FieldContent>
        </Field>
        {replaces && <p className="text-sm text-muted-foreground">{m.export_replaces()}</p>}
        <Button
          className="self-start"
          disabled={libraryId === undefined || preparing || prepare.isPending}
          onClick={() => libraryId !== undefined && prepare.mutate(libraryId)}
        >
          {prepare.isPending && <Spinner data-icon="inline-start" />}
          {m.export_prepare()}
        </Button>
        <ConfirmHidden
          open={confirming}
          onOpenChange={setConfirming}
          username={username}
          onConfirmed={() => libraryId !== undefined && prepare.mutate(libraryId)}
        />
      </CardContent>
    </Card>
  )
}

/** Opens the area of what the user hides, whose photos an export may hold. */
function ConfirmHidden({
  onConfirmed,
  onOpenChange,
  ...props
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  username: string
  onConfirmed: () => void
}) {
  return (
    <ConfirmIdentityDialog
      {...props}
      reason={m.export_confirm_reason()}
      purpose="hidden"
      onOpenChange={onOpenChange}
      onConfirmed={() => {
        onOpenChange(false)
        onConfirmed()
      }}
    />
  )
}

/** An export with hidden photos while their area is closed. */
function LockedCard({
  name,
  username,
  onUnlocked,
  remove,
}: {
  name: string
  username: string
  onUnlocked: () => void
  remove: ReactNode
}) {
  const [confirming, setConfirming] = useState(false)
  return (
    <Card>
      <CardContent className="flex flex-col items-start gap-4">
        <Item className="p-0">
          <ItemMedia variant="icon">
            <LockIcon />
          </ItemMedia>
          <ItemContent>
            <ItemTitle>{m.export_locked({ name })}</ItemTitle>
            <ItemDescription className="line-clamp-none">{m.export_locked_hint()}</ItemDescription>
          </ItemContent>
        </Item>
        <div className="flex flex-wrap gap-2">
          <Button size="sm" onClick={() => setConfirming(true)}>
            {m.hidden_unlock()}
          </Button>
          {remove}
        </div>
        <ConfirmHidden open={confirming} onOpenChange={setConfirming} username={username} onConfirmed={onUnlocked} />
      </CardContent>
    </Card>
  )
}

function ExportCard({ item, name, username }: { item: Export; name: string; username: string }) {
  const queryClient = useQueryClient()
  const [deleting, setDeleting] = useState(false)
  const remove = useMutation({
    mutationFn: () => deleteExport(item.id),
    onError: toastError,
    onSettled: async () => {
      setDeleting(false)
      await queryClient.invalidateQueries({ queryKey: exportsQuery.queryKey })
    },
  })
  const removal = (
    <>
      <Button variant="outline" size="sm" onClick={() => setDeleting(true)}>
        {m.export_delete()}
      </Button>
      <ConfirmDialog
        open={deleting}
        onOpenChange={setDeleting}
        pending={remove.isPending}
        onConfirm={() => remove.mutate()}
        confirmation={{
          title: m.export_delete_title(),
          description: m.export_delete_description(),
          confirm: m.export_delete(),
        }}
      />
    </>
  )

  if (item.state === 'locked') {
    return (
      <LockedCard
        name={name}
        username={username}
        onUnlocked={() => void queryClient.invalidateQueries({ queryKey: exportsQuery.queryKey })}
        remove={removal}
      />
    )
  }
  if (item.state === 'preparing') {
    return (
      <Card>
        <CardContent>
          <Item role="status" className="p-0">
            <ItemMedia variant="icon">
              <Spinner />
            </ItemMedia>
            <ItemContent>
              <ItemTitle>{m.export_preparing({ name })}</ItemTitle>
              <ItemDescription className="line-clamp-none">{m.export_preparing_hint()}</ItemDescription>
            </ItemContent>
          </Item>
        </CardContent>
      </Card>
    )
  }
  if (item.state === 'failed') {
    return (
      <Alert variant="destructive">
        <CircleAlertIcon />
        <AlertTitle>{m.export_failed({ name })}</AlertTitle>
        <AlertDescription className="flex flex-col items-start gap-3">
          {codeMessage(item.error ?? 'internal')}
          <Button
            variant="outline"
            size="sm"
            className="text-foreground"
            disabled={remove.isPending}
            onClick={() => remove.mutate()}
          >
            {m.export_dismiss()}
          </Button>
        </AlertDescription>
      </Alert>
    )
  }
  const photos = m.snapshot_photos({ count: item.photos, shown: formatCount(item.photos) })
  return (
    <Card>
      <CardHeader>
        <CardTitle>{m.export_ready({ name })}</CardTitle>
        <CardDescription>
          {photos} · {formatBytes(item.size)}
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col items-start gap-4">
        {item.parts.length === 0 ? (
          <p className="text-sm text-muted-foreground">{m.export_empty()}</p>
        ) : (
          <ItemGroup aria-label={m.export_parts({ name })} className="self-stretch">
            {item.parts.map((part) => (
              <PartItem key={part.number} item={item} part={part} />
            ))}
          </ItemGroup>
        )}
        {item.missing > 0 && (
          <Alert>
            <CircleAlertIcon />
            <AlertDescription>
              {m.export_missing({ count: item.missing, shown: formatCount(item.missing) })}
            </AlertDescription>
          </Alert>
        )}
        <div className="flex flex-col gap-2 text-sm text-pretty text-muted-foreground">
          <p>{m.export_how()}</p>
          <p>{m.export_moment({ date: formatDate(item.createdAt) })}</p>
          {item.expiresAt && <p>{m.export_until({ date: formatDate(item.expiresAt) })}</p>}
        </div>
        {removal}
      </CardContent>
    </Card>
  )
}

function PartItem({ item, part }: { item: Export; part: ExportPart }) {
  const title = m.export_part({ number: formatCount(part.number), total: formatCount(item.parts.length) })
  const period =
    part.from && part.to
      ? part.from === part.to
        ? formatDay(part.from)
        : formatDayRange(part.from, part.to)
      : m.export_undated()
  return (
    <Item role="listitem" size="sm" className="px-0">
      <ItemMedia variant="icon" className={part.downloaded ? 'text-primary' : undefined}>
        {part.downloaded ? <CircleCheckIcon /> : <FileArchiveIcon />}
      </ItemMedia>
      <ItemContent className="min-w-40">
        <ItemTitle>{title}</ItemTitle>
        <ItemDescription className="line-clamp-none">
          {period}
          <br />
          {m.snapshot_photos({ count: part.photos, shown: formatCount(part.photos) })} · {formatBytes(part.size)}
          {part.downloaded && ` · ${m.export_downloaded()}`}
        </ItemDescription>
      </ItemContent>
      <ItemActions>
        <a
          href={exportPartUrl(item.id, part.number)}
          download
          aria-label={m.export_download_part({ part: title })}
          className={cn(buttonVariants({ variant: 'outline', size: 'sm' }))}
        >
          <DownloadIcon data-icon="inline-start" />
          {part.downloaded ? m.export_download_again() : m.export_download()}
        </a>
      </ItemActions>
    </Item>
  )
}
