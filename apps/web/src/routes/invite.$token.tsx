import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, Link, useNavigate } from '@tanstack/react-router'
import { CircleAlertIcon } from 'lucide-react'
import { type FormEvent, type ReactNode, useState } from 'react'

import { AuthLayout } from '@/components/auth-layout'
import { OidcButtons } from '@/components/oidc-buttons'
import { RestoreBackup } from '@/components/restore-backup'
import { TextField } from '@/components/text-field'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button, buttonVariants } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { FieldGroup, FieldSeparator } from '@/components/ui/field'
import { Spinner } from '@/components/ui/spinner'
import {
  type AccountErrors,
  type AccountInput,
  NAME_MAX_LENGTH,
  PASSWORD_MIN_BYTES,
  USERNAME_MAX_LENGTH,
  validateAccount,
  validateNames,
} from '@/lib/account'
import { isApiError } from '@/lib/api/client'
import {
  acceptInvitation,
  backupQuery,
  invitationQuery,
  meQuery,
  serverInfoQuery,
  startOidcInvitation,
} from '@/lib/api/endpoints'
import { codeMessage, errorMessage } from '@/lib/api/errors'
import { errorCode } from '@/lib/error-code'
import type { InvitationAccept } from '@/lib/api/schema.gen'
import { PRODUCT_NAME } from '@/lib/product'
import { isRestoring } from '@/lib/snapshots'
import { m } from '@/paraglide/messages'

/** Accepting an invitation: the invited person creates their account and is signed in with it. */
export const Route = createFileRoute('/invite/$token')({
  // A provider that failed sends the browser back here with the code and the form as it was filled in.
  validateSearch: (search): { oidcError?: string; username?: string; name?: string } => ({
    oidcError: errorCode(search.oidcError),
    username: text(search.username, USERNAME_MAX_LENGTH),
    name: text(search.name, NAME_MAX_LENGTH),
  }),
  component: Invite,
})

const text = (value: unknown, max: number) =>
  typeof value === 'string' && value !== '' && [...value].length <= max ? value : undefined

function Invite() {
  const { token } = Route.useParams()
  const invitation = useQuery(invitationQuery(token))

  if (invitation.isPending) return <Loading />

  if (invitation.isError) return <InvalidInvitation token={token} error={invitation.error} />

  const { admin, first } = invitation.data
  if (admin && first) return <FirstInvitation token={token} />
  return <Welcome token={token} admin={admin} />
}

function Loading() {
  return (
    <div className="flex min-h-svh items-center justify-center">
      <Spinner className="size-6 text-muted-foreground" />
    </div>
  )
}

function InvalidInvitation({ token, error }: { token: string; error: Error }) {
  // A restored server no longer knows the invitation that restored it, but still tells its holder how that went.
  const backup = useQuery({ ...backupQuery(token), enabled: isApiError(error, 'invitation_not_found') })
  if (backup.isLoading) return <Loading />
  if (backup.data !== undefined) return <BackupPage token={token} />
  return (
    <AuthLayout title={m.invite_invalid_title()} description={errorMessage(error)}>
      <Link to="/sign-in" className={buttonVariants({ size: 'lg' })}>
        {m.invite_sign_in()}
      </Link>
    </AuthLayout>
  )
}

function BackupPage({ token, children }: { token: string; children?: ReactNode }) {
  return (
    <AuthLayout title={m.backup_title()} description={m.backup_description()}>
      <RestoreBackup token={token} />
      {children}
    </AuthLayout>
  )
}

/** The first admin's invitation offers to bring back an earlier server instead of starting empty. */
function FirstInvitation({ token }: { token: string }) {
  const [chosen, setChosen] = useState<boolean>()
  const restore = useQuery(backupQuery(token)).data?.restore
  // Whoever comes back to the link while it runs sees how far it is.
  const restoring = chosen ?? (isRestoring(restore) || restore?.state === 'done')

  if (restoring) {
    return (
      <BackupPage token={token}>
        {restore !== undefined && !isRestoring(restore) && restore.state !== 'done' && (
          <Button variant="ghost" onClick={() => setChosen(false)}>
            {m.backup_start_empty()}
          </Button>
        )}
      </BackupPage>
    )
  }
  return (
    <Welcome token={token} admin>
      <section className="flex flex-col items-center gap-3 text-center">
        <p className="text-sm text-muted-foreground">{m.backup_have_hint()}</p>
        <Button variant="outline" size="lg" onClick={() => setChosen(true)}>
          {m.backup_have()}
        </Button>
      </section>
    </Welcome>
  )
}

function Welcome({ token, admin, children }: { token: string; admin: boolean; children?: ReactNode }) {
  return (
    <AuthLayout
      title={admin ? m.invite_admin_title() : m.invite_title()}
      description={admin ? m.invite_admin_description() : m.invite_description({ product: PRODUCT_NAME })}
    >
      <InvitationForm token={token} />
      {children}
    </AuthLayout>
  )
}

function InvitationForm({ token }: { token: string }) {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const search = Route.useSearch()
  const [input, setInput] = useState<AccountInput>({
    username: search.username ?? '',
    name: search.name ?? '',
    password: '',
    confirmation: '',
  })
  const [errors, setErrors] = useState<AccountErrors>(
    search.oidcError === 'username_taken' ? { username: codeMessage(search.oidcError) } : {},
  )

  const mutation = useMutation({
    mutationFn: (request: InvitationAccept) => acceptInvitation(token, request),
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

  /** The provider needs no password; only the names are checked before going there. */
  const namesReady = () => {
    const names = validateNames(input)
    setErrors(names.errors)
    return Object.keys(names.errors).length === 0
  }

  const showAlert = mutation.isError && !isApiError(mutation.error, 'username_taken')
  const returned =
    search.oidcError !== undefined && search.oidcError !== 'username_taken' && !mutation.isError
      ? codeMessage(search.oidcError)
      : undefined

  return (
    <Card>
      <CardContent>
        <form noValidate onSubmit={submit} className="flex flex-col gap-6">
          {(showAlert || returned !== undefined) && (
            <Alert variant="destructive">
              <CircleAlertIcon />
              <AlertDescription>{showAlert ? errorMessage(mutation.error) : returned}</AlertDescription>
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
          <OidcButtons
            ready={namesReady}
            start={(provider) => {
              const { username, name } = validateNames(input)
              return startOidcInvitation(token, { providerId: provider.id, username, name })
            }}
            before={
              <FieldSeparator className="*:data-[slot=field-separator-content]:bg-card">
                {m.invite_or_provider()}
              </FieldSeparator>
            }
          />
        </form>
      </CardContent>
    </Card>
  )
}
