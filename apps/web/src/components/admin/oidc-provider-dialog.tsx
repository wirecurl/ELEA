import { useMutation } from '@tanstack/react-query'
import { CircleAlertIcon } from 'lucide-react'
import { type FormEvent, useState } from 'react'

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
import { FieldGroup } from '@/components/ui/field'
import { Spinner } from '@/components/ui/spinner'
import { ApiError } from '@/lib/api/client'
import { createOidcProvider, updateOidcProvider } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { OidcProvider, OidcProviderCreate, OidcProviderUpdate } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

type FieldName = 'name' | 'issuer' | 'clientId' | 'clientSecret'

/** The field an answer of the server is about; any other error is shown above the form. */
const FIELD_OF_ERROR = new Map<string, FieldName>([
  ['invalid_oidc_name', 'name'],
  ['invalid_oidc_issuer', 'issuer'],
  ['oidc_issuer_blocked', 'issuer'],
  ['oidc_issuer_mismatch', 'issuer'],
  ['oidc_unreachable', 'issuer'],
  ['oidc_provider_exists', 'issuer'],
  ['invalid_oidc_client', 'clientId'],
])

type Submission =
  { provider: OidcProvider; body: OidcProviderUpdate } | { provider: undefined; body: OidcProviderCreate }

/** Adding a provider, or changing the name, client id or client secret of `provider`. */
export function OidcProviderDialog({
  open,
  onOpenChange,
  provider,
  redirectUri,
  onSaved,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  provider: OidcProvider | undefined
  redirectUri: string
  onSaved: (provider: OidcProvider, added: boolean) => void
}) {
  const [generation, setGeneration] = useState(0)
  const mutation = useMutation({
    mutationFn: ({ provider, body }: Submission) =>
      provider ? updateOidcProvider(provider.id, body) : createOidcProvider(body),
    onSuccess: (saved, { provider }) => {
      onSaved(saved, provider === undefined)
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
        <ProviderForm
          key={generation}
          provider={provider}
          redirectUri={redirectUri}
          pending={mutation.isPending}
          error={mutation.error ?? undefined}
          onSubmit={(submission) => mutation.mutate(submission)}
        />
      </DialogContent>
    </Dialog>
  )
}

function ProviderForm({
  provider,
  redirectUri,
  pending,
  error,
  onSubmit,
}: {
  provider: OidcProvider | undefined
  redirectUri: string
  pending: boolean
  error: Error | undefined
  onSubmit: (submission: Submission) => void
}) {
  const [name, setName] = useState(provider?.name ?? '')
  const [issuer, setIssuer] = useState('')
  const [clientId, setClientId] = useState(provider?.clientId ?? '')
  const [clientSecret, setClientSecret] = useState('')
  const [missing, setMissing] = useState<Partial<Record<FieldName, string>>>({})

  const serverField = error instanceof ApiError ? FIELD_OF_ERROR.get(error.code) : undefined
  const errorAt = (field: FieldName) =>
    missing[field] ?? (error !== undefined && serverField === field ? errorMessage(error) : undefined)
  const general = error !== undefined && serverField === undefined ? errorMessage(error) : undefined

  const update: OidcProviderUpdate = {
    name: name.trim() === provider?.name ? undefined : name.trim(),
    clientId: clientId.trim() === provider?.clientId ? undefined : clientId.trim(),
    clientSecret: clientSecret === '' ? undefined : clientSecret,
  }
  const ready = provider === undefined || Object.values(update).some((value) => value !== undefined)

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const found: Partial<Record<FieldName, string>> = {}
    if (name.trim() === '') found.name = m.oidc_name_missing()
    if (provider === undefined && issuer.trim() === '') found.issuer = m.oidc_issuer_missing()
    if (clientId.trim() === '') found.clientId = m.oidc_client_id_missing()
    if (provider === undefined && clientSecret === '') found.clientSecret = m.oidc_client_secret_missing()
    setMissing(found)
    if (Object.keys(found).length > 0) return
    if (provider) onSubmit({ provider, body: update })
    else {
      const body = { name: name.trim(), issuer: issuer.trim(), clientId: clientId.trim(), clientSecret, enabled: true }
      onSubmit({ provider, body })
    }
  }

  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-6">
      <DialogHeader>
        <DialogTitle>{provider ? m.oidc_edit_title({ name: provider.name }) : m.oidc_add_title()}</DialogTitle>
        <DialogDescription className="wrap-anywhere">
          {provider ? m.oidc_edit_description({ issuer: provider.issuer }) : m.oidc_add_description({ redirectUri })}
        </DialogDescription>
      </DialogHeader>
      {general !== undefined && (
        <Alert variant="destructive">
          <CircleAlertIcon />
          <AlertDescription>{general}</AlertDescription>
        </Alert>
      )}
      <FieldGroup>
        <TextField
          label={m.oidc_name()}
          description={m.oidc_name_hint()}
          error={errorAt('name')}
          value={name}
          onChange={(event) => setName(event.target.value)}
          autoComplete="off"
        />
        {provider === undefined && (
          <TextField
            label={m.oidc_issuer()}
            description={m.oidc_issuer_hint()}
            error={errorAt('issuer')}
            value={issuer}
            onChange={(event) => setIssuer(event.target.value)}
            inputMode="url"
            autoComplete="off"
            spellCheck={false}
          />
        )}
        <TextField
          label={m.oidc_client_id()}
          error={errorAt('clientId')}
          value={clientId}
          onChange={(event) => setClientId(event.target.value)}
          autoComplete="off"
          spellCheck={false}
        />
        <TextField
          label={m.oidc_client_secret()}
          description={provider ? m.oidc_client_secret_keep_hint() : m.oidc_client_secret_hint()}
          error={errorAt('clientSecret')}
          type="password"
          value={clientSecret}
          onChange={(event) => setClientSecret(event.target.value)}
          autoComplete="new-password"
          spellCheck={false}
        />
      </FieldGroup>
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
        <Button type="submit" disabled={pending || !ready}>
          {pending && <Spinner data-icon="inline-start" />}
          {provider ? m.oidc_edit_submit() : m.oidc_add_submit()}
        </Button>
      </DialogFooter>
    </form>
  )
}
