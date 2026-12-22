import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useNavigate, useSearch } from '@tanstack/react-router'
import { CircleAlertIcon, LinkIcon } from 'lucide-react'
import { useEffect, useState } from 'react'
import { toast } from 'sonner'

import { ConfirmIdentityDialog } from '@/components/account/confirm-identity-dialog'
import { ConfirmDialog } from '@/components/confirm-dialog'
import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { isApiError } from '@/lib/api/client'
import { oidcSignInProvidersQuery, signInMethodsQuery, startOidcLink, unlinkOidcIdentity } from '@/lib/api/endpoints'
import { codeMessage, errorMessage } from '@/lib/api/errors'
import { formatDate } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

interface Row {
  id: string
  name: string
  linkedAt: string | undefined
}

/**
 * The providers the user may connect their account to, and the ones it is connected to. A connection, or signing in
 * again to confirm it is them, comes back to the account page with its outcome in the URL, which is shown once and
 * then taken out. `username` lets password managers fill the confirmation.
 */
export function OidcSection({ username }: { username: string }) {
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const { oidc, oidcError } = useSearch({ from: '/_app/account' })
  const [failure] = useState(oidcError)
  useEffect(() => {
    if (oidc === undefined && oidcError === undefined) return
    // The id keeps a second run of this effect from showing the toast twice.
    if (oidc === 'linked') toast.success(m.oidc_account_linked(), { id: 'oidc-linked' })
    if (oidc === 'confirmed') toast.success(m.oidc_account_confirmed(), { id: 'oidc-confirmed' })
    void navigate({ to: '/account', search: {}, replace: true })
  }, [oidc, oidcError, navigate])
  const providers = useQuery(oidcSignInProvidersQuery)
  const methods = useQuery(signInMethodsQuery)
  const [unlinking, setUnlinking] = useState<Row>()
  const [confirming, setConfirming] = useState(false)
  const [confirmingLink, setConfirmingLink] = useState<Row>()

  const link = useMutation({
    mutationFn: (row: Row) => startOidcLink(row.id),
    onSuccess: ({ url }) => window.location.assign(url),
    onError: (error, row) => {
      if (isApiError(error, 'confirmation_required')) setConfirmingLink(row)
    },
  })

  const unlink = useMutation({
    mutationFn: (row: Row) => unlinkOidcIdentity(row.id),
    onSuccess: (_, row) => toast.success(m.oidc_account_disconnected({ name: row.name })),
    onError: (error, row) => {
      // Gone already is what was asked for.
      if (isApiError(error, 'oidc_identity_not_found')) toast.success(m.oidc_account_disconnected({ name: row.name }))
      else toastError(error)
    },
    onSettled: async () => {
      setConfirming(false)
      await queryClient.invalidateQueries({ queryKey: signInMethodsQuery.queryKey })
    },
  })

  const identities = methods.data?.identities ?? []
  const rows: Row[] = [
    ...(providers.data ?? []).map((provider) => ({
      id: provider.id,
      name: provider.name,
      linkedAt: identities.find((identity) => identity.providerId === provider.id)?.linkedAt,
    })),
    // Identities at providers that are turned off cannot sign in, but can still be disconnected.
    ...identities
      .filter((identity) => !providers.data?.some((provider) => provider.id === identity.providerId))
      .map((identity) => ({ id: identity.providerId, name: identity.providerName, linkedAt: identity.linkedAt })),
  ]

  if (providers.isSuccess && methods.isSuccess && rows.length === 0) return null
  const linkFailed = link.isError && !isApiError(link.error, 'confirmation_required')
  const error = linkFailed ? errorMessage(link.error) : failure !== undefined ? codeMessage(failure) : undefined
  return (
    <Section title={m.oidc_account_title()} description={m.oidc_account_description()}>
      {error !== undefined && (
        <Alert variant="destructive">
          <CircleAlertIcon />
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      )}
      {providers.isPending || methods.isPending ? (
        <Skeleton className="h-18" />
      ) : providers.isError ? (
        <LoadError error={providers.error} onRetry={() => void providers.refetch()} />
      ) : methods.isError ? (
        <LoadError error={methods.error} onRetry={() => void methods.refetch()} />
      ) : (
        <ItemGroup>
          {rows.map((row) => (
            <Item key={row.id} role="listitem" variant="outline">
              <ItemMedia variant="icon">
                <LinkIcon />
              </ItemMedia>
              <ItemContent className="min-w-0 flex-[1_1_12rem]">
                <ItemTitle>{row.name}</ItemTitle>
                <ItemDescription>
                  {row.linkedAt === undefined
                    ? m.oidc_account_not_connected()
                    : m.oidc_account_connected({ date: formatDate(row.linkedAt) })}
                </ItemDescription>
              </ItemContent>
              <ItemActions className="ml-auto">
                {row.linkedAt === undefined ? (
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={link.isPending || link.isSuccess}
                    onClick={() => link.mutate(row)}
                  >
                    {link.isPending && link.variables.id === row.id && <Spinner data-icon="inline-start" />}
                    {m.oidc_account_connect()}
                  </Button>
                ) : (
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => {
                      setUnlinking(row)
                      setConfirming(true)
                    }}
                  >
                    {m.oidc_account_disconnect()}
                  </Button>
                )}
              </ItemActions>
            </Item>
          ))}
        </ItemGroup>
      )}
      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        pending={unlink.isPending}
        onConfirm={() => unlinking && unlink.mutate(unlinking)}
        confirmation={
          unlinking && {
            title: m.oidc_account_disconnect_title({ name: unlinking.name }),
            description: m.oidc_account_disconnect_description({ name: unlinking.name }),
            confirm: m.oidc_account_disconnect(),
            destructive: true,
          }
        }
      />
      <ConfirmIdentityDialog
        open={confirmingLink !== undefined}
        onOpenChange={(open) => {
          if (!open) setConfirmingLink(undefined)
        }}
        username={username}
        reason={m.confirm_reason_link({ name: confirmingLink?.name ?? '' })}
        onConfirmed={() => {
          if (confirmingLink !== undefined) link.mutate(confirmingLink)
          setConfirmingLink(undefined)
        }}
      />
    </Section>
  )
}
