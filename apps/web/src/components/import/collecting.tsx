import { useMutation, useQueryClient } from '@tanstack/react-query'

import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { importsQuery, scanImport } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { Import } from '@/lib/api/schema.gen'
import { formatBytes, formatCount } from '@/lib/format'
import { importUploads } from '@/lib/import'
import { importFiles, removeImportFile } from '@/lib/import/api'
import type { ImportUpload } from '@/lib/import/uploader'
import { toastError } from '@/lib/toast-error'
import type { FoundFile } from '@/lib/upload/dropped'
import { m } from '@/paraglide/messages'

import { Bar, DiscardButton, Expiry, Note, Problem, Step } from './import-step'
import { DropArea, PickFiles } from './pick-files'

/** How many files that failed are named. */
const NAMED = 5

/** The files of an import on their way to the server, from this page or a visit before. */
export function Collecting({ current, upload }: { current: Import; upload: ImportUpload | undefined }) {
  const queryClient = useQueryClient()
  const { files } = current
  const unfinished = files.count - files.complete
  const goOn = useMutation({
    mutationFn: async () => {
      importUploads.stop()
      if (unfinished > 0) {
        for (const file of await importFiles(current.id)) {
          if (file.receivedBytes < file.bytes) await removeImportFile(current.id, file.id)
        }
      }
      await scanImport(current.id)
    },
    onError: toastError,
    onSettled: () => queryClient.invalidateQueries({ queryKey: importsQuery.queryKey }),
  })
  const onPicked = (found: FoundFile[]) => importUploads.add(current.id, found)

  if (upload?.active) {
    return (
      <Step title={m.import_uploading_title()} description={m.import_uploading_description()}>
        <Bar
          label={m.import_uploading_title()}
          done={upload.bytesSent}
          total={upload.bytes}
          shown={m.import_uploading_progress({
            sent: formatBytes(upload.bytesSent),
            size: formatBytes(upload.bytes),
            done: formatCount(upload.filesDone),
            total: formatCount(upload.files),
          })}
        />
        {upload.current !== undefined && <p className="truncate text-sm text-muted-foreground">{upload.current}</p>}
        {upload.trouble === 'connection' && <Note>{m.upload_resuming()}</Note>}
        {upload.trouble === 'space' && <Note>{m.upload_held()}</Note>}
        {upload.trouble === 'originals' && <Note>{m.upload_held_originals()}</Note>}
        <div className="flex flex-wrap items-end justify-between gap-2">
          <PickFiles secondary onPicked={onPicked} />
          <div className="flex flex-1 flex-wrap justify-end gap-2">
            <DiscardButton current={current} />
            <Button variant="outline" onClick={() => importUploads.stop()}>
              {m.import_upload_stop()}
            </Button>
          </div>
        </div>
      </Step>
    )
  }

  const failed = upload?.failed ?? []
  const ended = upload?.error !== undefined || failed.length > 0
  return (
    <Step title={m.import_collecting_title()} description={ended ? undefined : m.import_collecting_description()}>
      {upload?.error !== undefined && <Problem>{errorMessage(upload.error)}</Problem>}
      {failed.length > 0 && (
        <Problem>
          {m.import_upload_failed({ count: failed.length, shown: formatCount(failed.length) })}
          <ul className="mt-1 flex flex-col gap-0.5">
            {failed.slice(0, NAMED).map(({ path, error }) => (
              <li key={path} className="wrap-anywhere">
                {path}: {errorMessage(error)}
              </li>
            ))}
          </ul>
        </Problem>
      )}
      <p className="text-sm tabular-nums">
        {m.import_arrived({
          done: formatCount(files.complete),
          total: formatCount(files.count),
          size: formatBytes(files.receivedBytes),
        })}
      </p>
      <DropArea onPicked={onPicked}>
        <p className="text-sm text-pretty">{m.import_pick_again()}</p>
        <PickFiles onPicked={onPicked} />
      </DropArea>
      <Expiry current={current} />
      <div className="flex flex-wrap justify-end gap-2">
        <DiscardButton current={current} />
        {files.complete > 0 && (
          <Button variant="outline" disabled={goOn.isPending} onClick={() => goOn.mutate()}>
            {goOn.isPending && <Spinner data-icon="inline-start" />}
            {unfinished > 0 || ended ? m.import_go_on_without() : m.import_look_through()}
          </Button>
        )}
        {ended && <Button onClick={() => importUploads.retry()}>{m.error_retry()}</Button>}
      </div>
    </Step>
  )
}
