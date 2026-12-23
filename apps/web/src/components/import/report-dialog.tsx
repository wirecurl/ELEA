import { useInfiniteQuery, useMutation } from '@tanstack/react-query'
import { DownloadIcon } from 'lucide-react'

import { LoadError } from '@/components/load-error'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { importReportQuery, wholeImportReport } from '@/lib/api/endpoints'
import type { Import } from '@/lib/api/schema.gen'
import { outcomeText, reasonText, reportCsv } from '@/lib/import/report'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** Hands the browser a text file to save. */
function save(name: string, text: string) {
  const url = URL.createObjectURL(new Blob([text], { type: 'text/csv;charset=utf-8' }))
  const link = document.createElement('a')
  link.href = url
  link.download = name
  link.click()
  URL.revokeObjectURL(url)
}

/** The files that did not come in and why, and those with something to know about them. */
export function ReportDialog({
  past,
  open,
  onOpenChange,
}: {
  past: Import
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  const report = useInfiniteQuery({ ...importReportQuery(past.id), enabled: open })
  const download = useMutation({
    mutationFn: () => wholeImportReport(past.id),
    onSuccess: (remarks) => save(`import-${past.createdAt.slice(0, 10)}.csv`, reportCsv(remarks)),
    onError: toastError,
  })
  const remarks = report.data?.pages.flatMap((page) => page.remarks) ?? []
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>{m.import_report_title()}</DialogTitle>
          <DialogDescription>{m.import_report_description()}</DialogDescription>
        </DialogHeader>
        {report.isPending ? (
          <Skeleton className="h-40" />
        ) : report.isError ? (
          <LoadError error={report.error} onRetry={() => void report.refetch()} />
        ) : remarks.length === 0 ? (
          <p className="text-sm">{m.import_report_empty()}</p>
        ) : (
          <ScrollArea className="h-80 rounded-2xl border">
            <ul className="flex flex-col divide-y">
              {remarks.map(({ file, path, outcome, reason }) => (
                <li key={`${file} ${path}`} className="flex flex-col gap-0.5 px-4 py-2.5 text-sm">
                  <span className="wrap-anywhere">{path}</span>
                  <span className="text-muted-foreground">
                    {outcomeText(outcome)}: {reasonText(reason)}
                  </span>
                </li>
              ))}
            </ul>
            {report.hasNextPage && (
              <div className="flex justify-center p-3">
                <Button
                  variant="outline"
                  size="sm"
                  disabled={report.isFetchingNextPage}
                  onClick={() => void report.fetchNextPage()}
                >
                  {report.isFetchingNextPage && <Spinner data-icon="inline-start" />}
                  {m.import_report_more()}
                </Button>
              </div>
            )}
          </ScrollArea>
        )}
        <DialogFooter>
          <DialogClose render={<Button variant="outline" />}>{m.ui_close()}</DialogClose>
          {remarks.length > 0 && (
            <Button disabled={download.isPending} onClick={() => download.mutate()}>
              {download.isPending ? <Spinner data-icon="inline-start" /> : <DownloadIcon data-icon="inline-start" />}
              {m.import_report_download()}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
