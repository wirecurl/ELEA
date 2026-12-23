import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useId } from 'react'
import { toast } from 'sonner'

import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Card, CardContent } from '@/components/ui/card'
import { Field, FieldContent, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { importFolderQuery, updateImportFolder } from '@/lib/api/endpoints'
import type { ImportFolder } from '@/lib/api/schema.gen'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** Who may import from the folder the server offers. */
export function ImportFolderSection() {
  const folder = useQuery(importFolderQuery)
  return (
    <Section title={m.import_folder_title()} description={m.import_folder_description()}>
      {folder.isPending ? (
        <Skeleton className="h-24" />
      ) : folder.isError ? (
        <LoadError error={folder.error} onRetry={() => void folder.refetch()} />
      ) : folder.data.configured ? (
        <OpenToAll folder={folder.data} />
      ) : (
        <p className="text-sm text-pretty text-muted-foreground">{m.import_folder_unset()}</p>
      )}
    </Section>
  )
}

function OpenToAll({ folder }: { folder: ImportFolder }) {
  const id = useId()
  const queryClient = useQueryClient()
  const change = useMutation({
    mutationFn: (open: boolean) => updateImportFolder({ open }),
    onSuccess: (changed) => {
      queryClient.setQueryData(importFolderQuery.queryKey, changed)
      toast.success(m.settings_saved())
    },
    onError: toastError,
  })
  return (
    <Card>
      <CardContent>
        <Field orientation="horizontal">
          <FieldContent>
            <FieldLabel htmlFor={id}>{m.import_folder_open()}</FieldLabel>
            <FieldDescription id={`${id}-about`}>{m.import_folder_open_description()}</FieldDescription>
          </FieldContent>
          <Switch
            id={id}
            aria-describedby={`${id}-about`}
            checked={folder.open}
            disabled={change.isPending}
            onCheckedChange={(open) => change.mutate(open)}
          />
        </Field>
      </CardContent>
    </Card>
  )
}
