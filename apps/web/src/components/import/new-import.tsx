import { useMutation, useQueryClient } from '@tanstack/react-query'
import { ChevronRightIcon } from 'lucide-react'
import { useState } from 'react'

import { Section } from '@/components/section'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { createImport, importsQuery } from '@/lib/api/endpoints'
import type { Import } from '@/lib/api/schema.gen'
import { importUploads } from '@/lib/import'
import { toastError } from '@/lib/toast-error'
import type { FoundFile } from '@/lib/upload/dropped'
import { m } from '@/paraglide/messages'

import { DropArea, PickFiles } from './pick-files'
import { ServerFolderDialog } from './server-folder-dialog'

const TAKEOUT_URL = 'https://takeout.google.com'

export function NewImport({ folderAvailable }: { folderAvailable: boolean }) {
  const queryClient = useQueryClient()
  const [browsing, setBrowsing] = useState(false)
  const show = (created: Import) =>
    queryClient.setQueryData(
      importsQuery.queryKey,
      (known) => known && { ...known, imports: [created, ...known.imports] },
    )
  const upload = useMutation({
    mutationFn: async (files: FoundFile[]) => ({ created: await createImport({}), files }),
    onSuccess: ({ created, files }) => {
      importUploads.add(created.id, files)
      show(created)
    },
    onError: toastError,
  })
  const read = useMutation({
    mutationFn: (folder: string) => createImport({ folder }),
    onSuccess: (created) => {
      setBrowsing(false)
      show(created)
    },
    onError: toastError,
  })
  const onPicked = (found: FoundFile[]) => {
    if (!upload.isPending) upload.mutate(found)
  }

  return (
    <Section title={m.import_title()} description={m.import_description()}>
      <Card>
        <CardContent className="flex flex-col gap-6">
          <DropArea onPicked={onPicked}>
            <p className="text-sm text-pretty">{m.import_pick_description()}</p>
            <PickFiles
              onPicked={onPicked}
              disabled={upload.isPending}
              onServerFolder={folderAvailable ? () => setBrowsing(true) : undefined}
            />
            <p className="text-sm text-pretty text-muted-foreground">{m.import_nothing_yet()}</p>
          </DropArea>
          <Guide />
        </CardContent>
      </Card>
      {folderAvailable && (
        <ServerFolderDialog
          open={browsing}
          onOpenChange={setBrowsing}
          choose={m.import_server_choose()}
          pending={read.isPending}
          onChosen={(folder) => read.mutate(folder)}
        />
      )}
    </Section>
  )
}

/** How to get one's photos from Google, step by step, and what else can be imported. */
function Guide() {
  return (
    <div className="flex flex-col gap-1">
      <Collapsible defaultOpen>
        <GuideTrigger>{m.import_guide_google()}</GuideTrigger>
        <CollapsibleContent>
          <ol className="flex list-decimal flex-col gap-2 pt-1 pb-4 pl-10 text-sm text-pretty marker:text-muted-foreground">
            <li>
              {m.import_guide_open()}{' '}
              <a
                href={TAKEOUT_URL}
                target="_blank"
                rel="noreferrer"
                className="font-medium text-primary underline underline-offset-4"
              >
                takeout.google.com
              </a>
            </li>
            <li>{m.import_guide_select()}</li>
            <li>{m.import_guide_format()}</li>
            <li>{m.import_guide_wait()}</li>
            <li>{m.import_guide_download()}</li>
          </ol>
          <p className="pb-4 pl-6 text-sm text-pretty text-muted-foreground">{m.import_guide_notes()}</p>
        </CollapsibleContent>
      </Collapsible>
      <Collapsible>
        <GuideTrigger>{m.import_guide_others()}</GuideTrigger>
        <CollapsibleContent>
          <p className="pt-1 pb-4 pl-6 text-sm text-pretty">{m.import_guide_others_text()}</p>
        </CollapsibleContent>
      </Collapsible>
    </div>
  )
}

function GuideTrigger({ children }: { children: string }) {
  return (
    <CollapsibleTrigger
      render={
        <Button
          variant="ghost"
          className="group -ml-2 h-auto min-h-9 max-w-full justify-start px-2 py-1 text-left whitespace-normal"
        />
      }
    >
      <ChevronRightIcon
        data-icon="inline-start"
        className="transition-transform duration-150 group-data-panel-open:rotate-90 motion-reduce:transition-none"
      />
      {children}
    </CollapsibleTrigger>
  )
}
