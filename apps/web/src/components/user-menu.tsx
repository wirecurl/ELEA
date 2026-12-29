import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Link, useNavigate } from '@tanstack/react-router'
import { CircleUserIcon, ImportIcon, KeyboardIcon, LogOutIcon, SettingsIcon } from 'lucide-react'

import { IconButton } from '@/components/icon-button'
import { PreferencesGroups } from '@/components/preferences'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { useShortcutsDialog } from '@/hooks/use-shortcuts'
import { signOut } from '@/lib/api/endpoints'
import type { Me } from '@/lib/api/schema.gen'
import { forgetCopiedColour } from '@/lib/copied-colour'
import { forgetChoice } from '@/lib/copies'
import { forgetScope } from '@/lib/library-scope'
import { initials } from '@/lib/initials'
import { HELP_KEY } from '@/lib/shortcuts'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

export function UserMenu({ me }: { me: Me }) {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const showShortcuts = useShortcutsDialog()
  const mutation = useMutation({
    mutationFn: signOut,
    onSuccess: async () => {
      await navigate({ to: '/sign-in' })
      queryClient.clear()
      forgetCopiedColour()
      forgetChoice()
      forgetScope()
    },
    onError: toastError,
  })

  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<IconButton size="icon-lg" className="rounded-full" label={m.user_menu_label()} />}>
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
        <DropdownMenuItem aria-keyshortcuts={HELP_KEY} onClick={showShortcuts}>
          <KeyboardIcon />
          {m.shortcuts_title()}
          <DropdownMenuShortcut aria-hidden>{HELP_KEY}</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuItem disabled={mutation.isPending} onClick={() => mutation.mutate()}>
          <LogOutIcon />
          {m.sign_out()}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
