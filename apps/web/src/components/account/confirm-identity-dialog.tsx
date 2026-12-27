import { useMutation, useQuery } from '@tanstack/react-query'
import { CircleAlertIcon, KeyRoundIcon, LogInIcon } from 'lucide-react'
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
  confirmWithPasskey,
  oidcSignInProvidersQuery,
  passkeysQuery,
  serverInfoQuery,
  signInMethodsQuery,
  startOidcConfirmation,
  startPasskeyConfirmation,
} from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { ConfirmationPurpose, OidcProviderName } from '@/lib/api/schema.gen'
import { getPasskey, passkeyFailure, passkeysSupported } from '@/lib/passkeys'
import { m } from '@/paraglide/messages'

/**
 * Asks the user to prove it is them before they add a lasting way to sign in or see what they hide (`reason` says
 * which): with their password, one of their passkeys, or by signing in again at a provider their account is connected
 * to. The server then allows it for a few minutes, only what `purpose` says. The password and a passkey call
 * `onConfirmed`; a provider sends the browser away and back to `returnTo`, a path of the app, or to the account page.
 */
export function ConfirmIdentityDialog({
  open,
  onOpenChange,
  username,
  reason,
  purpose = 'account',
  returnTo,
  onConfirmed,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  username: string
  reason: string
  purpose?: ConfirmationPurpose
  returnTo?: string
  onConfirmed: () => void
}) {
  const formId = useId()
  const methods = useQuery(signInMethodsQuery)
  const providers = useQuery(oidcSignInProvidersQuery)
  const server = useQuery(serverInfoQuery)
  const passkeysOn = server.data?.passkeys === true && passkeysSupported()
  const passkeys = useQuery({ ...passkeysQuery, enabled: passkeysOn })
  const [password, setPassword] = useState('')
  const [error, setError] = useState<string>()

  const confirm = useMutation({
    mutationFn: (entered: string) => confirmPassword(entered, purpose),
    onSuccess: () => {
      setPassword('')
      onConfirmed()
    },
    onError: (failure) => {
      if (isApiError(failure, 'wrong_password')) setError(errorMessage(failure))
    },
  })
  const reauthenticate = useMutation({
    mutationFn: (provider: OidcProviderName) => startOidcConfirmation(provider.id, { redirect: returnTo, purpose }),
    onSuccess: ({ url }) => window.location.assign(url),
  })
  const withPasskey = useMutation({
    mutationFn: async () => {
      const { challengeId, options } = await startPasskeyConfirmation()
      await confirmWithPasskey({ challengeId, credential: await getPasskey(options), purpose })
    },
    onSuccess: () => {
      setPassword('')
      onConfirmed()
    },
  })
  const busy = confirm.isPending || withPasskey.isPending || reauthenticate.isPending || reauthenticate.isSuccess

  const hasPassword = methods.data?.password !== false
  const hasPasskey = passkeysOn && (passkeys.data?.length ?? 0) > 0
  const linked = (providers.data ?? []).filter((provider) =>
    methods.data?.identities.some((identity) => identity.providerId === provider.id),
  )
  const unavailable =
    methods.isSuccess &&
    providers.isSuccess &&
    server.isSuccess &&
    (!passkeysOn || passkeys.isSuccess) &&
    !hasPassword &&
    !hasPasskey &&
    linked.length === 0
  // Only the last way the user tried reports, and a passkey prompt they cancelled reports nothing.
  const failure =
    confirm.isError && !isApiError(confirm.error, 'wrong_password')
      ? errorMessage(confirm.error)
      : reauthenticate.isError
        ? errorMessage(reauthenticate.error)
        : withPasskey.isError
          ? passkeyFailure(withPasskey.error)
          : undefined
  const resetAll = () => {
    confirm.reset()
    reauthenticate.reset()
    withPasskey.reset()
  }

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const missing = password === '' ? m.sign_in_password_missing() : undefined
    setError(missing)
    if (missing === undefined) {
      resetAll()
      confirm.mutate(password)
    }
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (busy) return
        if (!next) {
          setPassword('')
          setError(undefined)
          resetAll()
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
            <AlertDescription>{failure}</AlertDescription>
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
        {hasPassword && (hasPasskey || linked.length > 0) && (
          <FieldSeparator className="*:data-[slot=field-separator-content]:bg-popover">{m.sign_in_or()}</FieldSeparator>
        )}
        {(hasPasskey || linked.length > 0) && (
          <div className="flex flex-col gap-3">
            {hasPasskey && (
              <Button
                type="button"
                variant="outline"
                disabled={busy}
                onClick={() => {
                  resetAll()
                  withPasskey.mutate()
                }}
              >
                {withPasskey.isPending ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <KeyRoundIcon data-icon="inline-start" />
                )}
                {m.confirm_with_passkey()}
              </Button>
            )}
            {linked.map((provider) => (
              <Button
                key={provider.id}
                type="button"
                variant="outline"
                disabled={busy}
                onClick={() => {
                  resetAll()
                  reauthenticate.mutate(provider)
                }}
              >
                {reauthenticate.isPending && reauthenticate.variables.id === provider.id ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <LogInIcon data-icon="inline-start" />
                )}
                {m.confirm_with_provider({ name: provider.name })}
              </Button>
            ))}
            {linked.length > 0 && <FieldDescription>{m.confirm_provider_hint()}</FieldDescription>}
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
