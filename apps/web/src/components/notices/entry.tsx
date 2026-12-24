import { useMutation, useQueryClient } from '@tanstack/react-query'
import { cn } from 'cn'
import { CheckIcon } from 'lucide-react'
import type { ReactNode } from 'react'

import { IconButton } from '@/components/icon-button'
import { Item, ItemActions, ItemContent, ItemDescription, ItemTitle } from '@/components/ui/item'
import { isApiError } from '@/lib/api/client'
import { markNoticesSeen, noticesQuery } from '@/lib/api/endpoints'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** One entry of the bell; it stands out until the user marks it as seen. */
export function Entry({
  id,
  seenAt,
  title,
  description,
  details,
  actions,
}: {
  id: string
  seenAt?: string | null
  title: string
  description: string
  details?: ReactNode
  actions?: ReactNode
}) {
  const attention = !seenAt
  return (
    <Item
      role="listitem"
      size="sm"
      variant={attention ? 'muted' : 'default'}
      className="flex-nowrap items-start gap-2.5"
    >
      <span className={cn('mt-1.5 size-2 shrink-0 rounded-full', attention && 'bg-primary')}>
        {attention && <span className="sr-only">{m.notices_new()}</span>}
      </span>
      <ItemContent className="min-w-0">
        <ItemTitle className="line-clamp-2">{title}</ItemTitle>
        <ItemDescription className="line-clamp-none">{description}</ItemDescription>
        {details}
        <ItemActions className="mt-1 flex-wrap gap-1">
          {actions}
          {attention && <MarkSeen id={id} />}
        </ItemActions>
      </ItemContent>
    </Item>
  )
}

function MarkSeen({ id }: { id: string }) {
  const queryClient = useQueryClient()
  const mutation = useMutation({
    mutationFn: () => markNoticesSeen([id]),
    onError: (error) => {
      // Solved meanwhile: the refetch below takes it away.
      if (!isApiError(error, 'notice_not_found')) toastError(error)
    },
    onSettled: () => queryClient.invalidateQueries({ queryKey: noticesQuery.queryKey }),
  })
  return (
    <IconButton
      size="icon-sm"
      label={m.notices_mark_seen()}
      disabled={mutation.isPending}
      onClick={() => mutation.mutate()}
    >
      <CheckIcon />
    </IconButton>
  )
}
