import { useMutation } from '@tanstack/react-query'
import { CircleAlertIcon } from 'lucide-react'
import { type FormEvent, useId, useState } from 'react'

import { TextField } from '@/components/text-field'
import { Alert, AlertDescription } from '@/components/ui/alert'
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
import { Field, FieldDescription, FieldError, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Spinner } from '@/components/ui/spinner'
import { ApiError } from '@/lib/api/client'
import { createImmichSource, updateImmichSource } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { ImmichSource, ImmichSourceUpdate, User } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

type FieldName = 'baseUrl' | 'apiKey' | 'user'

/** The field an answer of the server is about; any other error is shown above the form. */
const FIELD_OF_ERROR = new Map<string, FieldName>([
  ['invalid_immich_address', 'baseUrl'],
  ['immich_address_blocked', 'baseUrl'],
  ['immich_unreachable', 'baseUrl'],
  ['invalid_immich_key', 'apiKey'],
  ['immich_key_rejected', 'apiKey'],
  ['immich_account_changed', 'apiKey'],
  ['immich_source_exists', 'user'],
  ['user_not_found', 'user'],
])

type Submission = { source: ImmichSource; body: ImmichSourceUpdate } | { source: undefined; body: NewSource }

interface NewSource {
  baseUrl: string
  apiKey: string
  userId: string
}

/**
 * Adding an Immich account, or changing the address or key of `source`. `candidates` are the users a new source
 * may import into.
 */
export function ImmichSourceDialog({
  open,
  onOpenChange,
  source,
  candidates,
  onSaved,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  source: ImmichSource | undefined
  candidates: User[]
  onSaved: (source: ImmichSource, added: boolean) => void
}) {
  const [generation, setGeneration] = useState(0)
  const mutation = useMutation({
    mutationFn: ({ source, body }: Submission) =>
      source ? updateImmichSource(source.id, body) : createImmichSource(body),
    onSuccess: (saved, { source }) => {
      onSaved(saved, source === undefined)
      onOpenChange(false)
    },
  })

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => mutation.isPending || onOpenChange(next)}
      onOpenChangeComplete={(isOpen) => {
        if (isOpen) return
        mutation.reset()
        setGeneration((value) => value + 1)
      }}
    >
      <DialogContent>
        <SourceForm
          key={generation}
          source={source}
          candidates={candidates}
          pending={mutation.isPending}
          error={mutation.error ?? undefined}
          onSubmit={(submission) => mutation.mutate(submission)}
        />
      </DialogContent>
    </Dialog>
  )
}

function SourceForm({
  source,
  candidates,
  pending,
  error,
  onSubmit,
}: {
  source: ImmichSource | undefined
  candidates: User[]
  pending: boolean
  error: Error | undefined
  onSubmit: (submission: Submission) => void
}) {
  const id = useId()
  const [baseUrl, setBaseUrl] = useState(source?.baseUrl ?? '')
  const [apiKey, setApiKey] = useState('')
  const [userId, setUserId] = useState<string | null>(null)
  const [missing, setMissing] = useState<Partial<Record<FieldName, string>>>({})
  const users = candidates.map((user) => ({ value: user.id, label: `${user.name} (${user.username})` }))

  const serverField = error instanceof ApiError ? FIELD_OF_ERROR.get(error.code) : undefined
  const errorAt = (field: FieldName) =>
    missing[field] ?? (error !== undefined && serverField === field ? errorMessage(error) : undefined)
  const general = error !== undefined && serverField === undefined ? errorMessage(error) : undefined

  const update: ImmichSourceUpdate = {
    baseUrl: baseUrl.trim() === source?.baseUrl ? undefined : baseUrl.trim(),
    apiKey: apiKey === '' ? undefined : apiKey,
  }
  const ready = source ? update.baseUrl !== undefined || update.apiKey !== undefined : users.length > 0

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const found: Partial<Record<FieldName, string>> = {}
    if (baseUrl.trim() === '') found.baseUrl = m.immich_url_missing()
    if (source === undefined && apiKey === '') found.apiKey = m.immich_key_missing()
    if (source === undefined && userId === null) found.user = m.immich_user_missing()
    setMissing(found)
    if (Object.keys(found).length > 0) return
    if (source) onSubmit({ source, body: update })
    else if (userId !== null) onSubmit({ source, body: { baseUrl: baseUrl.trim(), apiKey, userId } })
  }

  const userError = errorAt('user')
  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-6">
      <DialogHeader>
        <DialogTitle>{source ? m.immich_edit_title({ name: source.user.name }) : m.immich_add_title()}</DialogTitle>
        <DialogDescription>{source ? m.immich_edit_description() : m.immich_add_description()}</DialogDescription>
      </DialogHeader>
      {general !== undefined && (
        <Alert variant="destructive">
          <CircleAlertIcon />
          <AlertDescription>{general}</AlertDescription>
        </Alert>
      )}
      <FieldGroup>
        <TextField
          label={m.immich_url()}
          description={m.immich_url_hint()}
          error={errorAt('baseUrl')}
          value={baseUrl}
          onChange={(event) => setBaseUrl(event.target.value)}
          inputMode="url"
          autoComplete="off"
          spellCheck={false}
        />
        <TextField
          label={m.immich_key()}
          description={source ? m.immich_key_keep_hint() : m.immich_key_hint()}
          error={errorAt('apiKey')}
          type="password"
          value={apiKey}
          onChange={(event) => setApiKey(event.target.value)}
          autoComplete="new-password"
          spellCheck={false}
        />
        {source === undefined && (
          <Field data-invalid={userError !== undefined} data-disabled={users.length === 0}>
            <FieldLabel htmlFor={`${id}-user`}>{m.immich_user()}</FieldLabel>
            <Select items={users} value={userId} onValueChange={setUserId} disabled={users.length === 0}>
              <SelectTrigger
                id={`${id}-user`}
                className="w-full max-w-80"
                aria-invalid={userError !== undefined}
                aria-describedby={`${id}-user-description`}
              >
                <SelectValue placeholder={m.immich_user_placeholder()} />
              </SelectTrigger>
              <SelectContent>
                {users.map((user) => (
                  <SelectItem key={user.value} value={user.value}>
                    {user.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            {userError !== undefined ? (
              <FieldError id={`${id}-user-description`}>{userError}</FieldError>
            ) : (
              <FieldDescription id={`${id}-user-description`}>
                {users.length === 0 ? m.immich_user_none() : m.immich_user_hint()}
              </FieldDescription>
            )}
          </Field>
        )}
      </FieldGroup>
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
        <Button type="submit" disabled={pending || !ready}>
          {pending && <Spinner data-icon="inline-start" />}
          {source ? m.immich_edit_submit() : m.immich_add_submit()}
        </Button>
      </DialogFooter>
    </form>
  )
}
