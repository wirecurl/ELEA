import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Link, useNavigate } from '@tanstack/react-router'
import { CircleUserIcon, ImportIcon, LogOutIcon, SettingsIcon } from 'lucide-react'

import { PreferencesGroups } from '@/components/preferences'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { signOut } from '@/lib/api/endpoints'
import type { Me } from '@/lib/api/schema.gen'
import { initials } from '@/lib/initials'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

export function UserMenu({ me }: { me: Me }) {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const mutation = useMutation({
    mutationFn: signOut,
    onSuccess: async () => {
      await navigate({ to: '/sign-in' })
      queryClient.clear()
    },
    onError: toastError,
  })

  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={<Button variant="ghost" size="icon-lg" className="rounded-full" aria-label={m.user_menu_label()} />}
      >
        <span
          aria-hidden
          className="flex size-9 items-center justify-center rounded-full bg-primary/15 text-sm font-semibold text-primary"
        >
          {initials(me.name) || initials(me.username)}
        </span>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-60">
        <DropdownMenuGroup>
          <DropdownMenuLabel className="flex flex-col gap-0.5">
            <span className="truncate text-sm font-medium text-foreground">{me.name}</span>
            <span className="truncate">{me.username}</span>
          </DropdownMenuLabel>
        </DropdownMenuGroup>
        <DropdownMenuSeparator />
        <DropdownMenuItem render={<Link to="/account" />}>
          <CircleUserIcon />
          {m.nav_account()}
        </DropdownMenuItem>
        <DropdownMenuItem render={<Link to="/import" />}>
          <ImportIcon />
          {m.nav_import()}
        </DropdownMenuItem>
        {me.isAdmin && (
          <DropdownMenuItem render={<Link to="/admin" />}>
            <SettingsIcon />
            {m.nav_admin()}
          </DropdownMenuItem>
        )}
        <DropdownMenuSeparator />
        <PreferencesGroups />
        <DropdownMenuSeparator />
        <DropdownMenuItem disabled={mutation.isPending} onClick={() => mutation.mutate()}>
          <LogOutIcon />
          {m.sign_out()}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
