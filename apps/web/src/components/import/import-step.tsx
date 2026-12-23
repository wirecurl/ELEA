import { useMutation, useQueryClient } from '@tanstack/react-query'
import { CircleAlertIcon, InfoIcon } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { Section } from '@/components/section'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Progress } from '@/components/ui/progress'
import { isApiError } from '@/lib/api/client'
import { deleteImport, importsQuery } from '@/lib/api/endpoints'
import type { Import } from '@/lib/api/schema.gen'
import { formatDate } from '@/lib/format'
import { importUploads } from '@/lib/import'
import { percent } from '@/lib/import/state'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** Where an open import stands. */
export function Step({ title, description, children }: { title: string; description?: string; children: ReactNode }) {
  return (
    <Section title={title} description={description}>
      <Card>
        <CardContent className="flex flex-col gap-5">{children}</CardContent>
      </Card>
    </Section>
  )
}

export function Bar({ label, done, total, shown }: { label: string; done: number; total: number; shown?: string }) {
  return (
    <div className="flex flex-col gap-2 text-sm">
      {shown !== undefined && <span className="tabular-nums">{shown}</span>}
      <Progress value={percent(done, total)} aria-label={label} />
    </div>
  )
}

export function Note({ children }: { children: ReactNode }) {
  return (
    <Alert>
      <InfoIcon />
      <AlertDescription>{children}</AlertDescription>
    </Alert>
  )
}

export function Problem({ children }: { children: ReactNode }) {
  return (
    <Alert variant="destructive">
      <CircleAlertIcon />
      <AlertDescription>{children}</AlertDescription>
    </Alert>
  )
}

/** Drops an import that changed nothing yet, with everything uploaded for it. */
export function DiscardButton({ current }: { current: Import }) {
  const queryClient = useQueryClient()
  const [confirming, setConfirming] = useState(false)
  const discard = useMutation({
    mutationFn: () => {
      importUploads.stop()
      return deleteImport(current.id)
    },
    onError: (error) => {
      // Gone already is what was asked for.
      if (!isApiError(error, 'import_not_found')) toastError(error)
    },
    onSettled: () => queryClient.invalidateQueries({ queryKey: importsQuery.queryKey }),
  })
  return (
    <>
      <Button variant="ghost" onClick={() => setConfirming(true)}>
        {m.import_discard()}
      </Button>
      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        pending={discard.isPending}
        onConfirm={() => discard.mutate()}
        confirmation={{
          title: m.import_discard_title(),
          description: current.folder == null ? m.import_discard_description() : m.import_discard_folder_description(),
          confirm: m.import_discard(),
          destructive: true,
        }}
      />
    </>
  )
}

/** When an import that waits for its user goes with its files. */
export function Expiry({ current }: { current: Import }) {
  if (!current.expiresAt) return null
  const date = formatDate(current.expiresAt)
  return (
    <p className="text-sm text-muted-foreground">
      {current.folder == null ? m.import_expires({ date }) : m.import_expires_folder({ date })}
    </p>
  )
}
