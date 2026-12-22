import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { EllipsisIcon, ShieldIcon, ShieldOffIcon, UserCheckIcon, UserXIcon, type LucideIcon } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'

import { type Confirmation, ConfirmDialog } from '@/components/confirm-dialog'
import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Skeleton } from '@/components/ui/skeleton'
import { updateUser, usersQuery } from '@/lib/api/endpoints'
import type { User, UserUpdate } from '@/lib/api/schema.gen'
import { initials } from '@/lib/initials'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

type Change = 'promote' | 'demote' | 'disable' | 'enable'

const CHANGES: Record<
  Change,
  {
    label: () => string
    icon: LucideIcon
    update: UserUpdate
    confirmation: (name: string) => Confirmation
    done: (name: string) => string
  }
> = {
  promote: {
    label: m.users_promote,
    icon: ShieldIcon,
    update: { isAdmin: true },
    confirmation: (name) => ({
      title: m.users_promote_title({ name }),
      description: m.users_promote_description(),
      confirm: m.users_promote(),
    }),
    done: (name) => m.users_promoted({ name }),
  },
  demote: {
    label: m.users_demote,
    icon: ShieldOffIcon,
    update: { isAdmin: false },
    confirmation: (name) => ({
      title: m.users_demote_title({ name }),
      description: m.users_demote_description({ name }),
      confirm: m.users_demote(),
      destructive: true,
    }),
    done: (name) => m.users_demoted({ name }),
  },
  disable: {
    label: m.users_disable,
    icon: UserXIcon,
    update: { disabled: true },
    confirmation: (name) => ({
      title: m.users_disable_title({ name }),
      description: m.users_disable_description({ name }),
      confirm: m.users_disable(),
      destructive: true,
    }),
    done: (name) => m.users_disable_done({ name }),
  },
  enable: {
    label: m.users_enable,
    icon: UserCheckIcon,
    update: { disabled: false },
    confirmation: (name) => ({
      title: m.users_enable_title({ name }),
      description: m.users_enable_description({ name }),
      confirm: m.users_enable(),
    }),
    done: (name) => m.users_enable_done({ name }),
  },
}

interface Target {
  user: User
  change: Change
}

/** Every account with its rights. The signed-in admin's own account cannot be changed here. */
export function UsersSection({ meId }: { meId: string }) {
  const queryClient = useQueryClient()
  const users = useQuery(usersQuery)
  const [target, setTarget] = useState<Target>()
  const [confirming, setConfirming] = useState(false)

  const mutation = useMutation({
    mutationFn: ({ user, change }: Target) => updateUser(user.id, CHANGES[change].update),
    onSuccess: (changed, { change }) => {
      queryClient.setQueryData(usersQuery.queryKey, (list) =>
        list?.map((user) => (user.id === changed.id ? changed : user)),
      )
      toast.success(CHANGES[change].done(changed.name))
    },
    onError: async (error) => {
      toastError(error)
      // The list may be out of date, as with `last_admin` or `user_not_found`.
      await queryClient.invalidateQueries({ queryKey: usersQuery.queryKey })
    },
    onSettled: () => setConfirming(false),
  })

  const ask = (user: User, change: Change) => {
    setTarget({ user, change })
    setConfirming(true)
  }

  return (
    <Section title={m.users_title()} description={m.users_description()}>
      {users.isPending ? (
        <Skeleton className="h-36" />
      ) : users.isError ? (
        <LoadError error={users.error} onRetry={() => void users.refetch()} />
      ) : (
        <ItemGroup>
          {users.data.map((user) => (
            <Item key={user.id} role="listitem" variant="outline">
              <ItemMedia>
                <span
                  aria-hidden
                  className="flex size-10 items-center justify-center rounded-full bg-primary/15 text-sm font-semibold text-primary"
                >
                  {initials(user.name) || initials(user.username)}
                </span>
              </ItemMedia>
              <ItemContent className="min-w-0">
                <ItemTitle className="flex-wrap">
                  <span className="truncate">{user.name}</span>
                  {user.id === meId && <Badge variant="secondary">{m.users_you()}</Badge>}
                  {user.isAdmin && <Badge variant="outline">{m.users_admin()}</Badge>}
                  {user.disabled && <Badge variant="destructive">{m.users_disabled()}</Badge>}
                </ItemTitle>
                <ItemDescription className="truncate">{user.username}</ItemDescription>
              </ItemContent>
              {user.id !== meId && (
                <ItemActions>
                  <UserActions user={user} onChoose={(change) => ask(user, change)} />
                </ItemActions>
              )}
            </Item>
          ))}
        </ItemGroup>
      )}
      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        pending={mutation.isPending}
        onConfirm={() => target && mutation.mutate(target)}
        confirmation={target && CHANGES[target.change].confirmation(target.user.name)}
      />
    </Section>
  )
}

function UserActions({ user, onChoose }: { user: User; onChoose: (change: Change) => void }) {
  const changes: Change[] = [user.isAdmin ? 'demote' : 'promote', user.disabled ? 'enable' : 'disable']
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={<Button variant="ghost" size="icon" aria-label={m.users_actions({ name: user.name })} />}
      >
        <EllipsisIcon />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-64">
        {changes.map((change) => {
          const { label, icon: Icon } = CHANGES[change]
          return (
            <DropdownMenuItem
              key={change}
              variant={change === 'disable' ? 'destructive' : 'default'}
              onClick={() => onChoose(change)}
            >
              <Icon />
              {label()}
            </DropdownMenuItem>
          )
        })}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
