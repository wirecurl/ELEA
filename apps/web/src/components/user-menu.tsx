import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { LogOutIcon } from 'lucide-react'
import { toast } from 'sonner'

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
import { isApiError } from '@/lib/api/client'
import { signOut } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { Me } from '@/lib/api/schema.gen'
import { initials } from '@/lib/initials'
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
    onError: (error) => {
      // A session that is already gone is handled by the query client, which signs the app out.
      if (!isApiError(error, 'unauthenticated')) toast.error(errorMessage(error))
    },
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
