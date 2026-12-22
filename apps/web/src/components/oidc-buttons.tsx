import { useMutation, useQuery } from '@tanstack/react-query'
import { CircleAlertIcon, LogInIcon } from 'lucide-react'
import type { ReactNode } from 'react'

import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { oidcSignInProvidersQuery } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { OidcAuthorization, OidcProviderName } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

/**
 * A button per sign-in provider the server offers, between `before` and `after`, or nothing when there is none. A
 * click asks `start` for the provider's address, unless `ready` says no, and sends the browser there.
 */
export function OidcButtons({
  start,
  ready = () => true,
  before,
  after,
}: {
  start: (provider: OidcProviderName) => Promise<OidcAuthorization>
  ready?: () => boolean
  before?: ReactNode
  after?: ReactNode
}) {
  const providers = useQuery(oidcSignInProvidersQuery)
  const mutation = useMutation({ mutationFn: start, onSuccess: ({ url }) => window.location.assign(url) })

  if (!providers.data?.length) return null
  return (
    <>
      {before}
      {mutation.isError && (
        <Alert variant="destructive">
          <CircleAlertIcon />
          <AlertDescription>{errorMessage(mutation.error)}</AlertDescription>
        </Alert>
      )}
      <div className="flex flex-col gap-3">
        {providers.data.map((provider) => (
          <Button
            key={provider.id}
            type="button"
            variant="outline"
            size="lg"
            disabled={mutation.isPending || mutation.isSuccess}
            onClick={() => ready() && mutation.mutate(provider)}
          >
            {mutation.isPending && mutation.variables.id === provider.id ? (
              <Spinner data-icon="inline-start" />
            ) : (
              <LogInIcon data-icon="inline-start" />
            )}
            {m.sign_in_oidc({ name: provider.name })}
          </Button>
        ))}
      </div>
      {after}
    </>
  )
}
