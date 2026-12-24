import { useQuery } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { TriangleAlertIcon } from 'lucide-react'
import { type FormEvent, type ReactNode, useState } from 'react'
import { toast } from 'sonner'

import { AlbumRuleFields } from '@/components/albums/album-rule-fields'
import { AlbumRulePreview } from '@/components/albums/album-rule-preview'
import { ConfirmDialog } from '@/components/confirm-dialog'
import { LoadError } from '@/components/load-error'
import { TextField } from '@/components/text-field'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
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
import { FieldGroup } from '@/components/ui/field'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { draftOf, ruleOf, timeError } from '@/lib/album-rules'
import { isApiError } from '@/lib/api/client'
import { albumCriteriaQuery } from '@/lib/api/endpoints'
import type { Album, AlbumRule, RuleGone } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import { NAME_MAX_LENGTH, nameError } from '@/lib/names'
import { uuidv7 } from '@/lib/uuid'
import { m } from '@/paraglide/messages'

interface DialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
}

/** Creates a smart album and opens it, starting from the filters of a search or from nothing. */
export function CreateSmartAlbumDialog({
  rule,
  hasWords = false,
  open,
  onOpenChange,
  onCreated,
}: DialogProps & {
  rule?: AlbumRule
  /** Whether the search looked for words too, which no rule takes over. */
  hasWords?: boolean
  onCreated?: () => void
}) {
  const command = useCommand()
  const navigate = useNavigate()
  return (
    <RuleDialog open={open} onOpenChange={onOpenChange} pending={command.isPending}>
      <RuleForm
        title={m.smart_new()}
        description={[m.smart_new_description(), hasWords && m.smart_search_words()].filter(Boolean).join(' ')}
        submit={m.album_create()}
        named
        rule={rule}
        pending={command.isPending}
        onSubmit={(rule, name) => {
          const albumId = uuidv7()
          command.mutate(
            { type: 'createSmartAlbum', albumId, name, rule },
            {
              onSuccess: () => {
                onOpenChange(false)
                onCreated?.()
                void navigate({ to: '/albums/$albumId', params: { albumId } })
              },
            },
          )
        }}
      />
    </RuleDialog>
  )
}

/** Changes the criteria of a smart album. When others see it, the user is asked first, as they see what matches then. */
export function EditSmartAlbumDialog({ album, open, onOpenChange }: DialogProps & { album: Album }) {
  const command = useCommand({ handled: (error) => isApiError(error, 'future_photos_not_accepted') })
  const [asked, setAsked] = useState<{ open: boolean; rule?: AlbumRule }>({ open: false })
  const save = (rule: AlbumRule, acceptsFuturePhotos: boolean) =>
    command.mutate(
      { type: 'setAlbumRule', albumId: album.id, rule, acceptsFuturePhotos },
      {
        onSuccess: () => {
          setAsked((current) => ({ ...current, open: false }))
          toast.success(m.smart_saved())
          onOpenChange(false)
        },
        onError: (error) => setAsked({ open: isApiError(error, 'future_photos_not_accepted'), rule }),
      },
    )
  return (
    <RuleDialog open={open} onOpenChange={onOpenChange} pending={command.isPending}>
      <Criteria album={album} pending={command.isPending} onSubmit={(rule) => save(rule, false)} />
      <ConfirmDialog
        open={asked.open}
        onOpenChange={(open) => setAsked((current) => ({ ...current, open }))}
        confirmation={{
          title: m.smart_confirm_title(),
          description: m.smart_confirm_rule(),
          confirm: m.ui_save(),
        }}
        pending={command.isPending}
        onConfirm={() => asked.rule && save(asked.rule, true)}
      />
    </RuleDialog>
  )
}

/** The criteria as they stand when the dialog opens; later changes elsewhere do not touch what is being entered. */
function Criteria({
  album,
  pending,
  onSubmit,
}: {
  album: Album
  pending: boolean
  onSubmit: (rule: AlbumRule) => void
}) {
  const criteria = useQuery({ ...albumCriteriaQuery(album.id), staleTime: 0 })
  const title = m.smart_edit_title({ album: album.name })
  // What was loaded before may be older than what others did since.
  if (criteria.data && criteria.isFetchedAfterMount) {
    return (
      <RuleForm
        title={title}
        description={m.smart_edit_description()}
        submit={m.ui_save()}
        rule={criteria.data.rule}
        gone={criteria.data.gone}
        pending={pending}
        onSubmit={onSubmit}
      />
    )
  }
  return (
    <>
      <DialogHeader>
        <DialogTitle>{title}</DialogTitle>
      </DialogHeader>
      {criteria.isError ? (
        <LoadError error={criteria.error} onRetry={() => void criteria.refetch()} />
      ) : (
        <Skeleton role="status" aria-label={m.ui_loading()} className="h-64" />
      )}
    </>
  )
}

function RuleDialog({
  open,
  onOpenChange,
  pending,
  children,
}: DialogProps & { pending: boolean; children: ReactNode }) {
  return (
    <Dialog open={open} onOpenChange={(next) => pending || onOpenChange(next)}>
      <DialogContent className="sm:max-w-2xl">{children}</DialogContent>
    </Dialog>
  )
}

function RuleForm({
  title,
  description,
  submit,
  named = false,
  rule: initial,
  gone,
  pending,
  onSubmit,
}: {
  title: string
  description: string
  submit: string
  /** Whether it asks for a name too. */
  named?: boolean
  rule?: AlbumRule
  gone?: RuleGone
  pending: boolean
  onSubmit: (rule: AlbumRule, name: string) => void
}) {
  const [draft, setDraft] = useState(() => draftOf(initial, gone, new Date()))
  const [name, setName] = useState('')
  const [asked, setAsked] = useState(false)
  const rule = ruleOf(draft)
  const wrongTime = timeError(draft.time)
  const nameProblem = named ? nameError(name) : undefined
  const lost = gone !== undefined && Object.values(gone).some((entries) => entries.length > 0)

  const send = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setAsked(true)
    if (rule && nameProblem === undefined) onSubmit(rule, name.trim())
  }

  return (
    <form noValidate onSubmit={send} className="flex flex-col gap-5 tall:max-h-[calc(100dvh-5rem)]">
      <DialogHeader>
        <DialogTitle>{title}</DialogTitle>
        <DialogDescription>{description}</DialogDescription>
      </DialogHeader>
      {/* As wide as the dialog, so that nothing cuts off the rings around a field. */}
      <div className="-mx-6 flex-1 px-6 py-1 tall:min-h-0 tall:overflow-y-auto">
        <FieldGroup className="gap-5">
          {lost && (
            <Alert>
              <TriangleAlertIcon />
              <AlertTitle>{m.smart_gone_title()}</AlertTitle>
              <AlertDescription>{m.smart_gone_edit()}</AlertDescription>
            </Alert>
          )}
          {named && (
            <TextField
              label={m.name()}
              value={name}
              maxLength={NAME_MAX_LENGTH * 2}
              autoFocus
              error={asked ? nameProblem : undefined}
              onChange={(event) => setName(event.target.value)}
            />
          )}
          <AlbumRuleFields draft={draft} onChange={setDraft} asked={asked} />
        </FieldGroup>
      </div>
      <AlbumRulePreview
        rule={rule}
        // Once the user tried to go on, a wrong time says so itself.
        missing={wrongTime === undefined ? m.smart_preview_choose() : asked ? undefined : wrongTime}
        invalid={asked}
      />
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
        <Button type="submit" disabled={pending}>
          {pending && <Spinner data-icon="inline-start" />}
          {submit}
        </Button>
      </DialogFooter>
    </form>
  )
}
