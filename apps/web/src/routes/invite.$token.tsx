import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, Link, useNavigate } from '@tanstack/react-router'
import { CircleAlertIcon } from 'lucide-react'
import { type FormEvent, useState } from 'react'

import { AuthLayout } from '@/components/auth-layout'
import { TextField } from '@/components/text-field'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button, buttonVariants } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { FieldGroup } from '@/components/ui/field'
import { Spinner } from '@/components/ui/spinner'
import { type AccountErrors, type AccountInput, PASSWORD_MIN_BYTES, validateAccount } from '@/lib/account'
import { isApiError } from '@/lib/api/client'
import { acceptInvitation, invitationQuery, meQuery, serverInfoQuery } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { AcceptInvitationRequest } from '@/lib/api/types'
import { PRODUCT_NAME } from '@/lib/product'
import { m } from '@/paraglide/messages'

/** Accepting an invitation: the invited person creates their account and is signed in with it. */
export const Route = createFileRoute('/invite/$token')({
  component: Invite,
})

function Invite() {
  const { token } = Route.useParams()
  const invitation = useQuery(invitationQuery(token))

  if (invitation.isPending) {
    return (
      <div className="flex min-h-svh items-center justify-center">
        <Spinner className="size-6 text-muted-foreground" />
      </div>
    )
  }

  if (invitation.isError) {
    return (
      <AuthLayout title={m.invite_invalid_title()} description={errorMessage(invitation.error)}>
        <Link to="/sign-in" className={buttonVariants({ variant: 'outline', size: 'lg' })}>
          {m.invite_sign_in()}
        </Link>
      </AuthLayout>
    )
  }

  const { admin } = invitation.data
  return (
    <AuthLayout
      title={admin ? m.invite_admin_title() : m.invite_title()}
      description={admin ? m.invite_admin_description() : m.invite_description({ product: PRODUCT_NAME })}
    >
      <InvitationForm token={token} />
    </AuthLayout>
  )
}

function InvitationForm({ token }: { token: string }) {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const [input, setInput] = useState<AccountInput>({ username: '', name: '', password: '', confirmation: '' })
  const [errors, setErrors] = useState<AccountErrors>({})

  const mutation = useMutation({
    mutationFn: (request: AcceptInvitationRequest) => acceptInvitation(token, request),
    onSuccess: async (me) => {
      queryClient.setQueryData(meQuery.queryKey, me)
      // The first account ends the setup; the next look at the server must not see the old answer.
      queryClient.removeQueries({ queryKey: serverInfoQuery.queryKey })
      await navigate({ to: '/' })
    },
    onError: (error) => {
      if (isApiError(error, 'username_taken')) setErrors({ username: errorMessage(error) })
    },
  })

  const field = (key: keyof AccountInput) => ({
    name: key,
    value: input[key],
    error: errors[key],
    onChange: (event: { target: { value: string } }) =>
      setInput((current) => ({ ...current, [key]: event.target.value })),
  })

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const result = validateAccount(input)
    setErrors(result.errors ?? {})
    if (result.request) mutation.mutate(result.request)
  }

  const showAlert = mutation.isError && !isApiError(mutation.error, 'username_taken')

  return (
    <Card>
      <CardContent>
        <form noValidate onSubmit={submit} className="flex flex-col gap-6">
          {showAlert && (
            <Alert variant="destructive">
              <CircleAlertIcon />
              <AlertDescription>{errorMessage(mutation.error)}</AlertDescription>
            </Alert>
          )}
          <FieldGroup>
            <TextField
              label={m.field_username()}
              description={m.account_username_hint()}
              autoComplete="username"
              autoCapitalize="none"
              spellCheck={false}
              autoFocus
              {...field('username')}
            />
            <TextField
              label={m.field_name()}
              description={m.account_name_hint()}
              autoComplete="name"
              {...field('name')}
            />
            <TextField
              label={m.field_new_password()}
              description={m.account_password_hint({ min: PASSWORD_MIN_BYTES.toString() })}
              type="password"
              autoComplete="new-password"
              {...field('password')}
            />
            <TextField
              label={m.field_password_confirmation()}
              type="password"
              autoComplete="new-password"
              {...field('confirmation')}
            />
          </FieldGroup>
          <Button type="submit" size="lg" disabled={mutation.isPending}>
            {mutation.isPending && <Spinner data-icon="inline-start" />}
            {m.invite_submit()}
          </Button>
        </form>
      </CardContent>
    </Card>
  )
}
