import { useMutation, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, redirect, useNavigate } from '@tanstack/react-router'
import { CircleAlertIcon } from 'lucide-react'
import { type FormEvent, useState } from 'react'

import { AuthLayout } from '@/components/auth-layout'
import { OidcButtons } from '@/components/oidc-buttons'
import { PasskeySignIn } from '@/components/passkey-sign-in'
import { TextField } from '@/components/text-field'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { FieldGroup, FieldSeparator } from '@/components/ui/field'
import { Spinner } from '@/components/ui/spinner'
import { meQuery, serverInfoQuery, signIn, startOidcSignIn } from '@/lib/api/endpoints'
import { codeMessage, errorMessage } from '@/lib/api/errors'
import { errorCode } from '@/lib/error-code'
import { safeRedirect } from '@/lib/redirect'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/sign-in')({
  validateSearch: (search): { redirect?: string; oidcError?: string } => ({
    redirect: safeRedirect(search.redirect),
    oidcError: errorCode(search.oidcError),
  }),
  beforeLoad: async ({ context: { queryClient } }) => {
    const server = await queryClient.ensureQueryData(serverInfoQuery)
    if (server.needsSetup) throw redirect({ to: '/setup' })
  },
  component: SignIn,
})

interface Errors {
  username?: string
  password?: string
}

function SignIn() {
  const { redirect: target, oidcError } = Route.useSearch()
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [errors, setErrors] = useState<Errors>({})

  const signedIn = async () => {
    queryClient.removeQueries({ queryKey: meQuery.queryKey })
    await navigate({ href: target ?? '/' })
  }

  const mutation = useMutation({ mutationFn: signIn, onSuccess: signedIn })

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const request = { username: username.trim().toLowerCase(), password }
    const next: Errors = {
      username: request.username ? undefined : m.sign_in_username_missing(),
      password: request.password ? undefined : m.sign_in_password_missing(),
    }
    setErrors(next)
    if (next.username === undefined && next.password === undefined) mutation.mutate(request)
  }

  return (
    <AuthLayout title={m.sign_in_title()} description={m.sign_in_description()}>
      <Card>
        <CardContent className="flex flex-col gap-6">
          {oidcError !== undefined && !mutation.isError && (
            <Alert variant="destructive">
              <CircleAlertIcon />
              <AlertDescription>{codeMessage(oidcError)}</AlertDescription>
            </Alert>
          )}
          <OidcButtons
            start={(provider) => startOidcSignIn(provider.id, { redirect: target })}
            after={
              <FieldSeparator className="*:data-[slot=field-separator-content]:bg-card">
                {m.sign_in_or()}
              </FieldSeparator>
            }
          />
          <form noValidate onSubmit={submit} className="flex flex-col gap-6">
            {mutation.isError && (
              <Alert variant="destructive">
                <CircleAlertIcon />
                <AlertDescription>{errorMessage(mutation.error)}</AlertDescription>
              </Alert>
            )}
            <FieldGroup>
              <TextField
                label={m.field_username()}
                name="username"
                autoComplete="username webauthn"
                autoCapitalize="none"
                spellCheck={false}
                autoFocus
                value={username}
                onChange={(event) => setUsername(event.target.value)}
                error={errors.username}
              />
              <TextField
                label={m.field_password()}
                name="password"
                type="password"
                autoComplete="current-password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                error={errors.password}
              />
            </FieldGroup>
            <Button type="submit" size="lg" disabled={mutation.isPending}>
              {mutation.isPending && <Spinner data-icon="inline-start" />}
              {m.sign_in_submit()}
            </Button>
          </form>
          <PasskeySignIn onSignedIn={signedIn} />
        </CardContent>
      </Card>
      <p className="text-center text-sm text-balance text-muted-foreground">{m.sign_in_no_account()}</p>
    </AuthLayout>
  )
}
