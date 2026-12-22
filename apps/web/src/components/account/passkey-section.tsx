import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { CircleAlertIcon, EllipsisIcon, KeyRoundIcon, PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react'
import { type FormEvent, useState } from 'react'
import { toast } from 'sonner'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { LoadError } from '@/components/load-error'
import { NameDialog } from '@/components/name-dialog'
import { Section } from '@/components/section'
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
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { isApiError } from '@/lib/api/client'
import {
  confirmPasswordForPasskeys,
  deletePasskey,
  passkeysQuery,
  registerPasskey,
  renamePasskey,
  serverInfoQuery,
  signInMethodsQuery,
  startPasskeyRegistration,
} from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { Passkey } from '@/lib/api/schema.gen'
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
      if (isApiError(error, 'password_confirmation_required')) {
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
        <Button variant="outline" disabled={!supported || full || add.isPending} onClick={() => add.mutate()}>
          {add.isPending ? <Spinner data-icon="inline-start" /> : <PlusIcon data-icon="inline-start" />}
          {m.passkeys_add()}
        </Button>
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
      <ConfirmPasswordDialog
        open={confirming}
        onOpenChange={setConfirming}
        username={username}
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

  return (
    <Item role="listitem" variant="outline">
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
        <DropdownMenu>
          <DropdownMenuTrigger
            render={<Button variant="ghost" size="icon" aria-label={m.passkeys_actions({ name: passkey.name })} />}
          >
            <EllipsisIcon />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onClick={() => setRenaming(true)}>
              <PencilIcon />
              {m.passkeys_rename()}
            </DropdownMenuItem>
            <DropdownMenuItem variant="destructive" onClick={() => setDeleting(true)}>
              <Trash2Icon />
              {m.passkeys_delete()}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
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
    </Item>
  )
}

/** Asks for the password before a passkey is added; the server then allows adding for a few minutes. */
function ConfirmPasswordDialog({
  open,
  onOpenChange,
  username,
  onConfirmed,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  username: string
  onConfirmed: () => void
}) {
  const [password, setPassword] = useState('')
  const [error, setError] = useState<string>()
  const confirm = useMutation({
    mutationFn: confirmPasswordForPasskeys,
    onSuccess: () => {
      setPassword('')
      onConfirmed()
    },
    onError: (failure) => {
      if (isApiError(failure, 'wrong_password')) setError(errorMessage(failure))
    },
  })
  const formError = confirm.isError && !isApiError(confirm.error, 'wrong_password')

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
        if (confirm.isPending) return
        if (!next) {
          setPassword('')
          setError(undefined)
          confirm.reset()
        }
        onOpenChange(next)
      }}
    >
      <DialogContent>
        <form noValidate onSubmit={submit} className="flex flex-col gap-6">
          <DialogHeader>
            <DialogTitle>{m.passkeys_confirm_title()}</DialogTitle>
            <DialogDescription>{m.passkeys_confirm_description()}</DialogDescription>
          </DialogHeader>
          {formError && (
            <Alert variant="destructive">
              <CircleAlertIcon />
              <AlertDescription>{errorMessage(confirm.error)}</AlertDescription>
            </Alert>
          )}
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
          <DialogFooter>
            <DialogClose render={<Button variant="outline" disabled={confirm.isPending} />}>
              {m.ui_cancel()}
            </DialogClose>
            <Button type="submit" disabled={confirm.isPending}>
              {confirm.isPending && <Spinner data-icon="inline-start" />}
              {m.passkeys_confirm_submit()}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
