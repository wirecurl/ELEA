import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { CircleAlertIcon, KeyRoundIcon, PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'

import { ConfirmIdentityDialog } from '@/components/account/confirm-identity-dialog'
import { ConfirmDialog } from '@/components/confirm-dialog'
import { EntryContextMenu, EntryMenu } from '@/components/entry-menus'
import { IconButton } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
import { NameDialog } from '@/components/name-dialog'
import { Section } from '@/components/section'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { isApiError } from '@/lib/api/client'
import {
  deletePasskey,
  passkeysQuery,
  registerPasskey,
  renamePasskey,
  serverInfoQuery,
  signInMethodsQuery,
  startPasskeyRegistration,
} from '@/lib/api/endpoints'
import type { Passkey } from '@/lib/api/schema.gen'
import type { EntryGroups } from '@/lib/entries'
import { formatDate, formatDateTime } from '@/lib/format'
import { createPasskey, defaultPasskeyName, passkeyFailure, passkeysSupported } from '@/lib/passkeys'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** The server's limit. */
const MOST_PASSKEYS = 10

/** The user's passkeys, when the server offers them; `username` lets password managers fill the confirmation. */
export function PasskeySection({ username }: { username: string }) {
  const server = useQuery(serverInfoQuery)
  return server.data?.passkeys ? <Passkeys username={username} /> : null
}

function Passkeys({ username }: { username: string }) {
  const queryClient = useQueryClient()
  const passkeys = useQuery(passkeysQuery)
  const hasPassword = useQuery(signInMethodsQuery).data?.password !== false
  const [confirming, setConfirming] = useState(false)
  const supported = passkeysSupported()
  const full = (passkeys.data?.length ?? 0) >= MOST_PASSKEYS

  const add = useMutation({
    mutationFn: async () => {
      const { challengeId, options } = await startPasskeyRegistration()
      const credential = await createPasskey(options)
      return registerPasskey({ challengeId, name: defaultPasskeyName(navigator.userAgent), credential })
    },
    onSuccess: (passkey) => toast.success(m.passkeys_added({ name: passkey.name })),
    onError: (error) => {
      if (isApiError(error, 'confirmation_required')) {
        setConfirming(true)
        return
      }
      const message = passkeyFailure(error)
      if (message !== undefined) toast.error(message)
    },
    onSettled: () => queryClient.invalidateQueries({ queryKey: passkeysQuery.queryKey }),
  })

  return (
    <Section
      title={m.passkeys_title()}
      description={hasPassword ? m.passkeys_description() : m.passkeys_description_no_password()}
      action={
        <IconButton
          label={m.passkeys_add()}
          disabled={!supported || full || add.isPending}
          onClick={() => add.mutate()}
        >
          {add.isPending ? <Spinner /> : <PlusIcon />}
        </IconButton>
      }
    >
      {!supported && (
        <Alert>
          <CircleAlertIcon />
          <AlertDescription>{m.passkeys_unsupported()}</AlertDescription>
        </Alert>
      )}
      {passkeys.isPending ? (
        <Skeleton className="h-18" />
      ) : passkeys.isError ? (
        <LoadError error={passkeys.error} onRetry={() => void passkeys.refetch()} />
      ) : passkeys.data.length === 0 ? (
        <Empty className="border border-dashed">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <KeyRoundIcon />
            </EmptyMedia>
            <EmptyTitle>{m.passkeys_empty_title()}</EmptyTitle>
            <EmptyDescription>{m.passkeys_empty_description()}</EmptyDescription>
          </EmptyHeader>
          <EmptyContent>
            <Button disabled={!supported || add.isPending} onClick={() => add.mutate()}>
              {add.isPending && <Spinner data-icon="inline-start" />}
              {m.passkeys_add()}
            </Button>
          </EmptyContent>
        </Empty>
      ) : (
        <>
          <ItemGroup>
            {passkeys.data.map((passkey) => (
              <PasskeyItem key={passkey.id} passkey={passkey} />
            ))}
          </ItemGroup>
          {full && <p className="text-sm text-muted-foreground">{m.passkeys_limit()}</p>}
        </>
      )}
      <ConfirmIdentityDialog
        open={confirming}
        onOpenChange={setConfirming}
        username={username}
        reason={m.confirm_reason_passkey()}
        onConfirmed={() => {
          setConfirming(false)
          add.mutate()
        }}
      />
    </Section>
  )
}

function PasskeyItem({ passkey }: { passkey: Passkey }) {
  const queryClient = useQueryClient()
  const [renaming, setRenaming] = useState(false)
  const [deleting, setDeleting] = useState(false)
  const refresh = () => queryClient.invalidateQueries({ queryKey: passkeysQuery.queryKey })
  const missing = (error: unknown) => {
    // Deleted elsewhere: the list is out of date, which the refetch shows.
    if (isApiError(error, 'passkey_not_found')) toast.info(m.error_passkey_not_found())
    else toastError(error)
  }

  const remove = useMutation({
    mutationFn: () => deletePasskey(passkey.id),
    onSuccess: () => toast.success(m.passkeys_deleted({ name: passkey.name })),
    onError: missing,
    onSettled: async () => {
      setDeleting(false)
      await refresh()
    },
  })

  const groups: EntryGroups = [
    [{ key: 'rename', label: m.passkeys_rename(), icon: PencilIcon, run: () => setRenaming(true) }],
    [
      {
        key: 'delete',
        label: m.passkeys_delete(),
        icon: Trash2Icon,
        destructive: true,
        run: () => setDeleting(true),
      },
    ],
  ]

  return (
    <EntryContextMenu groups={groups} render={<Item role="listitem" variant="outline" />}>
      <ItemMedia variant="icon">
        <KeyRoundIcon />
      </ItemMedia>
      <ItemContent className="min-w-0">
        <ItemTitle>
          <span className="truncate">{passkey.name}</span>
        </ItemTitle>
        <ItemDescription className="line-clamp-none">
          {passkey.lastUsedAt
            ? m.passkeys_last_used({ date: formatDateTime(passkey.lastUsedAt) })
            : m.passkeys_never_used()}
          <br />
          {m.passkeys_created({ date: formatDate(passkey.createdAt) })}
        </ItemDescription>
      </ItemContent>
      <ItemActions>
        <EntryMenu label={m.passkeys_actions({ name: passkey.name })} groups={groups} />
      </ItemActions>
      <NameDialog
        open={renaming}
        onOpenChange={setRenaming}
        title={m.passkeys_rename_title()}
        submit={m.passkeys_rename()}
        initial={passkey.name}
        onSubmit={async (name) => {
          if (name === passkey.name) return
          try {
            await renamePasskey(passkey.id, name)
          } catch (error) {
            missing(error)
            throw error
          } finally {
            await refresh()
          }
        }}
      />
      <ConfirmDialog
        open={deleting}
        onOpenChange={setDeleting}
        pending={remove.isPending}
        onConfirm={() => remove.mutate()}
        confirmation={{
          title: m.passkeys_delete_title({ name: passkey.name }),
          description: m.passkeys_delete_description(),
          confirm: m.passkeys_delete(),
          destructive: true,
        }}
      />
    </EntryContextMenu>
  )
}
