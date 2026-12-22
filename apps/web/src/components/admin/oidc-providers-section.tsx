import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  CheckIcon,
  CopyIcon,
  EllipsisIcon,
  InfoIcon,
  KeyRoundIcon,
  PencilIcon,
  PlusIcon,
  Trash2Icon,
} from 'lucide-react'
import { useId, useState } from 'react'
import { toast } from 'sonner'

import { OidcProviderDialog } from '@/components/admin/oidc-provider-dialog'
import { ConfirmDialog } from '@/components/confirm-dialog'
import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Empty, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { Field, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { isApiError } from '@/lib/api/client'
import { deleteOidcProvider, oidcProvidersQuery, updateOidcProvider } from '@/lib/api/endpoints'
import type { OidcProvider } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** The OpenID Connect providers people may sign in with, once they connected their account to one. */
export function OidcProvidersSection() {
  const queryClient = useQueryClient()
  const providers = useQuery(oidcProvidersQuery)
  const [editing, setEditing] = useState<OidcProvider>()
  const [dialogOpen, setDialogOpen] = useState(false)
  const [deleting, setDeleting] = useState<OidcProvider>()
  const [confirming, setConfirming] = useState(false)

  const refresh = () => queryClient.invalidateQueries({ queryKey: oidcProvidersQuery.queryKey })

  const toggle = useMutation({
    mutationFn: ({ provider, enabled }: { provider: OidcProvider; enabled: boolean }) =>
      updateOidcProvider(provider.id, { enabled }),
    onSuccess: (changed) =>
      toast.success(
        changed.enabled ? m.oidc_turned_on({ name: changed.name }) : m.oidc_turned_off({ name: changed.name }),
      ),
    onError: toastError,
    onSettled: refresh,
  })

  const remove = useMutation({
    mutationFn: (provider: OidcProvider) => deleteOidcProvider(provider.id),
    onSuccess: (_, provider) => toast.success(m.oidc_deleted({ name: provider.name })),
    onError: (error, provider) => {
      // Gone already is what was asked for.
      if (isApiError(error, 'oidc_provider_not_found')) toast.success(m.oidc_deleted({ name: provider.name }))
      else toastError(error)
    },
    onSettled: async () => {
      setConfirming(false)
      await refresh()
    },
  })

  const redirectUri = providers.data?.redirectUri ?? undefined
  const openDialog = (provider: OidcProvider | undefined) => {
    setEditing(provider)
    setDialogOpen(true)
  }

  return (
    <Section
      title={m.oidc_title()}
      description={m.oidc_description()}
      action={
        <Button onClick={() => openDialog(undefined)} disabled={redirectUri === undefined}>
          <PlusIcon data-icon="inline-start" />
          {m.oidc_add()}
        </Button>
      }
    >
      {providers.isPending ? (
        <Skeleton className="h-28" />
      ) : providers.isError ? (
        <LoadError error={providers.error} onRetry={() => void providers.refetch()} />
      ) : (
        <>
          {redirectUri === undefined ? (
            <Alert>
              <InfoIcon />
              <AlertDescription>{m.oidc_public_url_missing()}</AlertDescription>
            </Alert>
          ) : (
            <RedirectUri uri={redirectUri} />
          )}
          {providers.data.providers.length === 0 ? (
            <Empty className="border border-dashed p-6">
              <EmptyHeader>
                <EmptyTitle className="text-sm font-normal text-muted-foreground">{m.oidc_empty()}</EmptyTitle>
              </EmptyHeader>
            </Empty>
          ) : (
            <ItemGroup>
              {providers.data.providers.map((provider) => (
                <ProviderItem
                  key={provider.id}
                  provider={provider}
                  canEnable={redirectUri !== undefined}
                  toggling={toggle.isPending && toggle.variables.provider.id === provider.id}
                  onToggle={(enabled) => toggle.mutate({ provider, enabled })}
                  onEdit={() => openDialog(provider)}
                  onDelete={() => {
                    setDeleting(provider)
                    setConfirming(true)
                  }}
                />
              ))}
            </ItemGroup>
          )}
        </>
      )}
      {redirectUri !== undefined && (
        <OidcProviderDialog
          open={dialogOpen}
          onOpenChange={setDialogOpen}
          provider={editing}
          redirectUri={redirectUri}
          onSaved={(saved, added) => {
            toast.success(added ? m.oidc_added({ name: saved.name }) : m.oidc_saved({ name: saved.name }))
            void refresh()
          }}
        />
      )}
      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        pending={remove.isPending}
        onConfirm={() => deleting && remove.mutate(deleting)}
        confirmation={
          deleting && {
            title: m.oidc_delete_title({ name: deleting.name }),
            description: m.oidc_delete_description({ name: deleting.name }),
            confirm: m.oidc_delete(),
            destructive: true,
          }
        }
      />
    </Section>
  )
}

/** The address to enter at the provider, which sends people back there after signing in. */
function RedirectUri({ uri }: { uri: string }) {
  const id = useId()
  const [copied, setCopied] = useState(false)

  const copy = () =>
    navigator.clipboard.writeText(uri).then(
      () => setCopied(true),
      () => toast.error(m.oidc_copy_failed()),
    )

  return (
    <Field>
      <FieldLabel htmlFor={id}>{m.oidc_redirect_uri()}</FieldLabel>
      <div className="flex gap-2">
        <Input
          id={id}
          value={uri}
          readOnly
          aria-describedby={`${id}-description`}
          onFocus={(event) => event.target.select()}
        />
        <Button variant="secondary" onClick={() => void copy()}>
          {copied ? <CheckIcon data-icon="inline-start" /> : <CopyIcon data-icon="inline-start" />}
          {copied ? m.oidc_copied() : m.oidc_copy()}
        </Button>
      </div>
      <FieldDescription id={`${id}-description`}>{m.oidc_redirect_uri_hint()}</FieldDescription>
    </Field>
  )
}

function ProviderItem({
  provider,
  canEnable,
  toggling,
  onToggle,
  onEdit,
  onDelete,
}: {
  provider: OidcProvider
  canEnable: boolean
  toggling: boolean
  onToggle: (enabled: boolean) => void
  onEdit: () => void
  onDelete: () => void
}) {
  const { name } = provider
  return (
    <Item role="listitem" variant="outline">
      <ItemMedia variant="icon">
        <KeyRoundIcon />
      </ItemMedia>
      <ItemContent className="min-w-0 flex-[1_1_14rem]">
        <ItemTitle className="flex-wrap">
          <span className="truncate">{name}</span>
          {!provider.enabled && <Badge variant="secondary">{m.oidc_off()}</Badge>}
        </ItemTitle>
        <ItemDescription className="line-clamp-none wrap-anywhere">
          {provider.issuer}
          <br />
          {m.oidc_client({ clientId: provider.clientId })}
          <br />
          {m.oidc_linked_users({ count: formatCount(provider.linkedUsers) })}
        </ItemDescription>
      </ItemContent>
      <ItemActions className="ml-auto">
        <Switch
          checked={provider.enabled}
          onCheckedChange={onToggle}
          disabled={toggling || (!provider.enabled && !canEnable)}
          aria-label={m.oidc_enabled({ name })}
        />
        <DropdownMenu>
          <DropdownMenuTrigger render={<Button variant="ghost" size="icon" aria-label={m.oidc_actions({ name })} />}>
            <EllipsisIcon />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="w-56">
            <DropdownMenuItem onClick={onEdit} disabled={!canEnable}>
              <PencilIcon />
              {m.oidc_edit()}
            </DropdownMenuItem>
            <DropdownMenuItem variant="destructive" onClick={onDelete}>
              <Trash2Icon />
              {m.oidc_delete()}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </ItemActions>
    </Item>
  )
}
