import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { toast } from 'sonner'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { Section } from '@/components/section'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { deletedFilesQuery, forgetDeletedFiles } from '@/lib/api/endpoints'
import { formatCount } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** How many files the user deleted for good, which no device backs up again, and a way to take that back. */
export function DeletedFilesSection() {
  const queryClient = useQueryClient()
  const count = useQuery(deletedFilesQuery).data?.count ?? 0
  const [confirming, setConfirming] = useState(false)
  const forget = useMutation({
    mutationFn: forgetDeletedFiles,
    onSuccess: () => toast.success(m.deleted_files_forgotten()),
    onError: toastError,
    onSettled: async () => {
      setConfirming(false)
      await queryClient.invalidateQueries({ queryKey: deletedFilesQuery.queryKey })
    },
  })
  // Most people never need this, so it takes no room until there is something to take back.
  if (count === 0) return null

  return (
    <Section title={m.deleted_files_title()} description={m.deleted_files_description()}>
      <Card>
        <CardContent className="flex flex-wrap items-center justify-between gap-3">
          <p className="text-sm">{m.deleted_files_count({ count, shown: formatCount(count) })}</p>
          <Button variant="outline" size="sm" onClick={() => setConfirming(true)}>
            {m.deleted_files_forget()}
          </Button>
        </CardContent>
      </Card>
      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        pending={forget.isPending}
        onConfirm={() => forget.mutate()}
        confirmation={{
          title: m.deleted_files_forget_title(),
          description: m.deleted_files_forget_description(),
          confirm: m.deleted_files_forget(),
        }}
      />
    </Section>
  )
}
