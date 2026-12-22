import { useMutation, useQuery } from '@tanstack/react-query'
import { CircleAlertIcon, LogInIcon } from 'lucide-react'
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
import { FieldDescription, FieldSeparator } from '@/components/ui/field'
import { Spinner } from '@/components/ui/spinner'
import { isApiError } from '@/lib/api/client'
import {
  confirmPassword,
  oidcSignInProvidersQuery,
  signInMethodsQuery,
  startOidcConfirmation,
} from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { OidcProviderName } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

/**
 * Asks the user to prove it is them before they add a lasting way to sign in (`reason` says which): with their
 * password, or by signing in again at a provider their account is connected to. The server then allows it for a few
 * minutes. The password calls `onConfirmed`; a provider sends the browser away and back to the account page.
 */
export function ConfirmIdentityDialog({
  open,
  onOpenChange,
  username,
  reason,
  onConfirmed,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  username: string
  reason: string
  onConfirmed: () => void
}) {
  const formId = useId()
  const methods = useQuery(signInMethodsQuery)
  const providers = useQuery(oidcSignInProvidersQuery)
  const [password, setPassword] = useState('')
  const [error, setError] = useState<string>()

  const confirm = useMutation({
    mutationFn: confirmPassword,
    onSuccess: () => {
      setPassword('')
      onConfirmed()
    },
    onError: (failure) => {
      if (isApiError(failure, 'wrong_password')) setError(errorMessage(failure))
    },
  })
  const reauthenticate = useMutation({
    mutationFn: (provider: OidcProviderName) => startOidcConfirmation(provider.id),
    onSuccess: ({ url }) => window.location.assign(url),
  })
  const busy = confirm.isPending || reauthenticate.isPending || reauthenticate.isSuccess

  const hasPassword = methods.data?.password !== false
  const linked = (providers.data ?? []).filter((provider) =>
    methods.data?.identities.some((identity) => identity.providerId === provider.id),
  )
  const unavailable = methods.isSuccess && providers.isSuccess && !hasPassword && linked.length === 0
  const failure =
    confirm.isError && !isApiError(confirm.error, 'wrong_password')
      ? confirm.error
      : reauthenticate.isError
        ? reauthenticate.error
        : undefined

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const missing = password === '' ? m.sign_in_password_missing() : undefined
    setError(missing)
    if (missing === undefined) confirm.mutate(password)
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (busy) return
        if (!next) {
          setPassword('')
          setError(undefined)
          confirm.reset()
          reauthenticate.reset()
        }
        onOpenChange(next)
      }}
    >
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{m.confirm_title()}</DialogTitle>
          <DialogDescription>{reason}</DialogDescription>
        </DialogHeader>
        {failure !== undefined && (
          <Alert variant="destructive">
            <CircleAlertIcon />
            <AlertDescription>{errorMessage(failure)}</AlertDescription>
          </Alert>
        )}
        {unavailable && (
          <Alert>
            <CircleAlertIcon />
            <AlertDescription>{m.confirm_unavailable()}</AlertDescription>
          </Alert>
        )}
        {hasPassword && (
          <form id={formId} noValidate onSubmit={submit}>
            <input type="text" name="username" autoComplete="username" value={username} hidden readOnly />
            <TextField
              label={m.field_password()}
              name="password"
              type="password"
              autoComplete="current-password"
              autoFocus
              value={password}
              error={error}
              onChange={(event) => {
                setPassword(event.target.value)
                setError(undefined)
              }}
            />
          </form>
        )}
        {hasPassword && linked.length > 0 && (
          <FieldSeparator className="*:data-[slot=field-separator-content]:bg-popover">{m.sign_in_or()}</FieldSeparator>
        )}
        {linked.length > 0 && (
          <div className="flex flex-col gap-3">
            {linked.map((provider) => (
              <Button
                key={provider.id}
                type="button"
                variant="outline"
                disabled={busy}
                onClick={() => reauthenticate.mutate(provider)}
              >
                {reauthenticate.isPending && reauthenticate.variables.id === provider.id ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <LogInIcon data-icon="inline-start" />
                )}
                {m.confirm_with_provider({ name: provider.name })}
              </Button>
            ))}
            <FieldDescription>{m.confirm_provider_hint()}</FieldDescription>
          </div>
        )}
        <DialogFooter>
          <DialogClose render={<Button variant="outline" disabled={busy} />}>{m.ui_cancel()}</DialogClose>
          {hasPassword && (
            <Button type="submit" form={formId} disabled={busy}>
              {confirm.isPending && <Spinner data-icon="inline-start" />}
              {m.confirm_submit()}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
