import { useMutation, useQuery, useQueryClient, useSuspenseQuery } from '@tanstack/react-query'
import { createFileRoute, Link, redirect, useNavigate } from '@tanstack/react-router'
import { CircleAlertIcon, CircleCheckIcon, LaptopIcon, SmartphoneIcon } from 'lucide-react'
import { useState } from 'react'

import { ConfirmIdentityDialog } from '@/components/account/confirm-identity-dialog'
import { AuthLayout } from '@/components/auth-layout'
import { LoadError } from '@/components/load-error'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button, buttonVariants } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Item, ItemContent, ItemDescription, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Spinner } from '@/components/ui/spinner'
import { isApiError } from '@/lib/api/client'
import { appSignInQuery, approveAppSignIn, cancelAppSignIn, meQuery, signOut } from '@/lib/api/endpoints'
import { codeMessage, errorMessage } from '@/lib/api/errors'
import type { AppSignInAnswer } from '@/lib/api/schema.gen'
import { forgetCopiedColour } from '@/lib/copied-colour'
import { forgetChoice } from '@/lib/copies'
import { errorCode } from '@/lib/error-code'
import { PLATFORMS } from '@/lib/platforms'
import { PRODUCT_NAME } from '@/lib/product'
import { m } from '@/paraglide/messages'

/**
 * An app signing in through the system browser: the signed-in person approves or cancels it, and the browser goes on
 * to the app with the answer. Without a session it sends the person to sign-in and back here after.
 */
export const Route = createFileRoute('/app-sign-in')({
  // A provider that confirmed the session, or failed to, sends the browser back here with `oidc` or `oidcError`.
  validateSearch: (search): { request?: string; oidc?: 'confirmed'; oidcError?: string } => ({
    request: typeof search.request === 'string' && search.request !== '' ? search.request : undefined,
    oidc: search.oidc === 'confirmed' ? 'confirmed' : undefined,
    oidcError: errorCode(search.oidcError),
  }),
  beforeLoad: async ({ context: { queryClient }, location }) => {
    try {
      await queryClient.ensureQueryData(meQuery)
    } catch (error) {
      if (isApiError(error, 'unauthenticated')) {
        throw redirect({ to: '/sign-in', search: { redirect: location.href } })
      }
      throw error
    }
  },
  component: AppSignIn,
})

function AppSignIn() {
  const { request } = Route.useSearch()
  return request === undefined ? <Ended /> : <Waiting id={request} />
}

/** The request was answered, ran out or never existed: only the app can start again. */
function Ended() {
  return (
    <AuthLayout title={m.app_sign_in_ended_title()} description={m.error_app_sign_in_not_found()}>
      <Link to="/" className={buttonVariants({ size: 'lg' })}>
        {m.app_sign_in_home()}
      </Link>
    </AuthLayout>
  )
}

function Waiting({ id }: { id: string }) {
  const { oidc, oidcError } = Route.useSearch()
  const { data: me } = useSuspenseQuery(meQuery)
  const request = useQuery(appSignInQuery(id))
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const [confirming, setConfirming] = useState(false)
  const here = `/app-sign-in?request=${encodeURIComponent(id)}`

  const goToApp = ({ url }: AppSignInAnswer) => window.location.assign(url)
  const approve = useMutation({
    mutationFn: () => approveAppSignIn(id),
    onSuccess: goToApp,
    onError: (error) => {
      if (isApiError(error, 'confirmation_required')) setConfirming(true)
    },
  })
  const cancel = useMutation({ mutationFn: () => cancelAppSignIn(id), onSuccess: goToApp })
  const switchAccount = useMutation({
    mutationFn: signOut,
    onSuccess: async () => {
      await navigate({ to: '/sign-in', search: { redirect: here } })
      queryClient.clear()
      forgetCopiedColour()
      forgetChoice()
    },
  })

  if (request.isPending) {
    return (
      <div className="flex min-h-svh items-center justify-center">
        <Spinner className="size-6 text-muted-foreground" />
      </div>
    )
  }
  if (request.isError) {
    if (isApiError(request.error, 'app_sign_in_not_found')) return <Ended />
    return (
      <AuthLayout title={m.app_sign_in_ended_title()}>
        <LoadError error={request.error} onRetry={() => void request.refetch()} />
      </AuthLayout>
    )
  }

  const answered = approve.isSuccess || cancel.isSuccess
  const busy = approve.isPending || cancel.isPending || switchAccount.isPending || answered
  const failure = [approve, cancel, switchAccount].find(
    (mutation) => mutation.isError && !isApiError(mutation.error, 'confirmation_required'),
  )?.error
  if (isApiError(failure, 'app_sign_in_not_found')) return <Ended />
  const { deviceName } = request.data
  const platform = PLATFORMS[request.data.platform]

  return (
    <AuthLayout
      title={m.app_sign_in_title({ device: deviceName })}
      description={m.app_sign_in_description({ product: PRODUCT_NAME, platform: platform.label() })}
    >
      <Card>
        <CardContent className="flex flex-col gap-6">
          {failure !== undefined && (
            <Alert variant="destructive">
              <CircleAlertIcon />
              <AlertDescription>{errorMessage(failure)}</AlertDescription>
            </Alert>
          )}
          {failure === undefined && oidcError !== undefined && (
            <Alert variant="destructive">
              <CircleAlertIcon />
              <AlertDescription>{codeMessage(oidcError)}</AlertDescription>
            </Alert>
          )}
          {failure === undefined && oidcError === undefined && oidc === 'confirmed' && (
            <Alert>
              <CircleCheckIcon />
              <AlertDescription>{m.app_sign_in_confirmed()}</AlertDescription>
            </Alert>
          )}
          <Item variant="muted">
            <ItemMedia variant="icon">{platform.phone ? <SmartphoneIcon /> : <LaptopIcon />}</ItemMedia>
            <ItemContent>
              <ItemTitle>{deviceName}</ItemTitle>
              <ItemDescription>{platform.label()}</ItemDescription>
            </ItemContent>
          </Item>
          <p className="text-sm text-muted-foreground">{m.app_sign_in_access()}</p>
          <div className="flex flex-col-reverse gap-3 sm:flex-row sm:justify-end">
            <Button variant="outline" size="lg" disabled={busy} onClick={() => cancel.mutate()}>
              {cancel.isPending && <Spinner data-icon="inline-start" />}
              {m.ui_cancel()}
            </Button>
            <Button size="lg" disabled={busy} onClick={() => approve.mutate()}>
              {approve.isPending && <Spinner data-icon="inline-start" />}
              {m.app_sign_in_approve()}
            </Button>
          </div>
          {answered && (
            <p role="status" className="text-center text-sm text-muted-foreground">
              {m.app_sign_in_returning()}
            </p>
          )}
        </CardContent>
      </Card>
      <p className="text-center text-sm text-balance text-muted-foreground">
        {m.app_sign_in_account({ name: me.name, username: me.username })}{' '}
        <Button
          variant="link"
          className="h-auto p-0 align-baseline"
          disabled={busy}
          onClick={() => switchAccount.mutate()}
        >
          {m.app_sign_in_switch()}
        </Button>
      </p>
      <ConfirmIdentityDialog
        open={confirming}
        onOpenChange={setConfirming}
        username={me.username}
        reason={m.app_sign_in_confirm_reason()}
        returnTo={here}
        onConfirmed={() => {
          setConfirming(false)
          approve.mutate()
        }}
      />
    </AuthLayout>
  )
}
