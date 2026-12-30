import { useState } from 'react'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { Section } from '@/components/section'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemTitle } from '@/components/ui/item'
import { undoImport } from '@/lib/api/endpoints'
import { codeMessage } from '@/lib/api/errors'
import type { Import } from '@/lib/api/schema.gen'
import { formatBytes, formatCount, formatDateTime } from '@/lib/format'
import { m } from '@/paraglide/messages'

import { ReportDialog } from './report-dialog'
import { useImportStep } from './use-import-step'

/** The imports that are over, with their reports, and a way to take each back. */
export function PastImports({ imports, canUndo }: { imports: readonly Import[]; canUndo: boolean }) {
  const step = useImportStep()
  const [reported, setReported] = useState<Import>()
  const [reporting, setReporting] = useState(false)
  const [undone, setUndone] = useState<Import>()
  const [confirming, setConfirming] = useState(false)
  return (
    <Section title={m.import_past_title()} description={m.import_past_description()}>
      <ItemGroup>
        {imports.map((one) => (
          <PastImport
            key={one.id}
            past={one}
            canUndo={canUndo}
            onReport={() => {
              setReported(one)
              setReporting(true)
            }}
            onUndo={() => {
              setUndone(one)
              setConfirming(true)
            }}
          />
        ))}
      </ItemGroup>
      {reported && <ReportDialog key={reported.id} past={reported} open={reporting} onOpenChange={setReporting} />}
      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        pending={step.isPending}
        onConfirm={() => undone && step.mutate(() => undoImport(undone.id), { onSettled: () => setConfirming(false) })}
        confirmation={
          undone && {
            title: m.import_undo_title(),
            description: m.import_undo_description({ shown: formatCount(undone.progress.created) }),
            confirm: m.import_undo(),
            destructive: true,
          }
        }
      />
    </Section>
  )
}

function PastImport({
  past,
  canUndo,
  onReport,
  onUndo,
}: {
  past: Import
  canUndo: boolean
  onReport: () => void
  onUndo: () => void
}) {
  const { progress, state } = past
  const date = formatDateTime(past.startedAt ?? past.createdAt)
  const left = progress.skipped + progress.failed
  const counted: [number, (inputs: { count: number; shown: string }) => string][] =
    state === 'undone'
      ? [
          [progress.undone, m.import_past_undone],
          [progress.created, m.import_past_kept],
          [progress.updated, m.import_past_updated],
        ]
      : [
          [progress.created, m.import_past_created],
          [progress.extended, m.import_past_extended],
          [progress.present, m.import_past_present],
          [progress.updated, m.import_past_updated],
          [progress.repeated, m.import_past_repeated],
        ]
  counted.push([left, m.import_past_left])
  const lines = counted
    .filter(([count]) => count > 0)
    .map(([count, line]) => line({ count, shown: formatCount(count) }))
  if (past.freedBytes > 0) lines.push(m.import_past_freed({ size: formatBytes(past.freedBytes) }))
  if (past.problem) lines.push(codeMessage(past.problem))
  return (
    <Item role="listitem" variant="outline" aria-label={m.import_past_of({ date })}>
      <ItemContent className="min-w-0 flex-[1_1_16rem]">
        <ItemTitle className="flex-wrap">
          <span>{date}</span>
          {past.automatic && <Badge variant="outline">{m.import_automatic()}</Badge>}
          {state === 'cancelled' && <Badge variant="secondary">{m.import_state_cancelled()}</Badge>}
          {state === 'undone' && <Badge variant="secondary">{m.import_state_undone()}</Badge>}
        </ItemTitle>
        <ItemDescription className="line-clamp-none tabular-nums">
          {lines.map((line) => (
            <span key={line} className="block">
              {line}
            </span>
          ))}
        </ItemDescription>
      </ItemContent>
      <ItemActions className="ml-auto flex-wrap">
        <Button variant="outline" size="sm" aria-label={m.import_report_of({ date })} onClick={onReport}>
          {m.import_report()}
        </Button>
        {past.undoable && (
          <Button
            variant="ghost"
            size="sm"
            aria-label={m.import_undo_of({ date })}
            disabled={!canUndo}
            onClick={onUndo}
          >
            {m.import_undo()}
          </Button>
        )}
      </ItemActions>
    </Item>
  )
}
