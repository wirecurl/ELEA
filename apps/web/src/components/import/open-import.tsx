import { useState } from 'react'
import { toast } from 'sonner'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { cancelImport, pauseImport, resumeImport, scanImport } from '@/lib/api/endpoints'
import { codeMessage } from '@/lib/api/errors'
import type { Import } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { settled } from '@/lib/import/state'
import type { ImportUpload } from '@/lib/import/uploader'
import { m } from '@/paraglide/messages'

import { Collecting } from './collecting'
import { ImportPreview } from './import-preview'
import { Bar, DiscardButton, Expiry, Note, Problem, Step } from './import-step'
import { useImportStep } from './use-import-step'

/** The import the user has not finished yet, by where it stands. */
export function OpenImport({ current, upload }: { current: Import; upload: ImportUpload | undefined }) {
  // More files for an import that was looked through take it back to collecting.
  if (upload?.active) return <Collecting current={current} upload={upload} />
  switch (current.state) {
    case 'collecting':
      return <Collecting current={current} upload={upload} />
    case 'scanning':
      return <Scanning current={current} />
    case 'ready':
      // A start that is refused leaves the choices as they were.
      return <ImportPreview key={current.id} current={current} />
    case 'failed':
      return current.startedAt ? <Running current={current} /> : <NotRead current={current} />
    case 'undoing':
      return (
        <Step title={m.import_undoing_title()} description={m.import_undoing_description()}>
          <Bar label={m.import_undoing_title()} done={current.progress.undone} total={undoneOf(current)} />
        </Step>
      )
    default:
      return <Running current={current} />
  }
}

const undoneOf = ({ progress }: Import) => progress.created + progress.extended + progress.undone

function Scanning({ current }: { current: Import }) {
  const { files, folder } = current
  return (
    <Step title={m.import_scanning_title()} description={m.import_scanning_description()}>
      {current.waiting ? (
        <Note>{m.import_waiting()}</Note>
      ) : folder == null ? (
        <Bar
          label={m.import_scanning_title()}
          done={files.scanned}
          total={files.count}
          shown={m.import_scanning_files({ done: formatCount(files.scanned), total: formatCount(files.count) })}
        />
      ) : (
        <p role="status" className="flex items-center gap-2 text-sm">
          <Spinner />
          {m.import_scanning_found({ count: current.progress.total, shown: formatCount(current.progress.total) })}
        </p>
      )}
      <div className="flex flex-wrap justify-end gap-2">
        <DiscardButton current={current} />
      </div>
    </Step>
  )
}

/** The files could not be looked through. */
function NotRead({ current }: { current: Import }) {
  const step = useImportStep()
  return (
    <Step title={m.import_not_read_title()}>
      <Problem>{codeMessage(current.problem ?? 'internal')}</Problem>
      <Expiry current={current} />
      <div className="flex flex-wrap justify-end gap-2">
        <DiscardButton current={current} />
        <Button disabled={step.isPending} onClick={() => step.mutate(() => scanImport(current.id))}>
          {step.isPending && <Spinner data-icon="inline-start" />}
          {m.error_retry()}
        </Button>
      </div>
    </Step>
  )
}

function Running({ current }: { current: Import }) {
  const step = useImportStep()
  const [cancelling, setCancelling] = useState(false)
  const { progress, state } = current
  const done = settled(current)
  const running = state === 'running'
  const title = running
    ? m.import_running_title()
    : state === 'paused'
      ? m.import_paused_title()
      : m.import_failed_title()
  return (
    <Step title={title} description={running ? m.import_running_description() : undefined}>
      {current.waiting && <Note>{m.import_waiting()}</Note>}
      {current.problem && <Problem>{codeMessage(current.problem)}</Problem>}
      <Bar
        label={title}
        done={done}
        total={progress.total}
        shown={m.import_progress({ done: formatCount(done), total: formatCount(progress.total) })}
      />
      <p className="text-sm text-muted-foreground tabular-nums">
        {m.import_counts({
          created: formatCount(progress.created),
          present: formatCount(progress.present),
          left: formatCount(progress.skipped + progress.failed),
        })}
      </p>
      <Expiry current={current} />
      <div className="flex flex-wrap justify-end gap-2">
        <Button variant="ghost" disabled={step.isPending} onClick={() => setCancelling(true)}>
          {m.import_cancel()}
        </Button>
        {running ? (
          <Button
            variant="outline"
            disabled={step.isPending}
            onClick={() => step.mutate(() => pauseImport(current.id))}
          >
            {m.import_pause()}
          </Button>
        ) : (
          <Button disabled={step.isPending} onClick={() => step.mutate(() => resumeImport(current.id))}>
            {m.import_resume()}
          </Button>
        )}
      </div>
      <ConfirmDialog
        open={cancelling}
        onOpenChange={setCancelling}
        pending={step.isPending}
        onConfirm={() =>
          step.mutate(() => cancelImport(current.id), {
            onSuccess: () => toast.success(m.import_cancelled()),
            onSettled: () => setCancelling(false),
          })
        }
        confirmation={{
          title: m.import_cancel_title(),
          description: m.import_cancel_description(),
          confirm: m.import_cancel(),
          destructive: true,
        }}
      />
    </Step>
  )
}
