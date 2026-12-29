import { useQuery } from '@tanstack/react-query'
import { ChevronDownIcon } from 'lucide-react'
import type { ReactNode } from 'react'

import { HistoryPart, HistoryState } from '@/components/history-list'
import { LoadError } from '@/components/load-error'
import { Button } from '@/components/ui/button'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { Skeleton } from '@/components/ui/skeleton'
import { editHistoryQuery } from '@/lib/api/endpoints'
import type { Session } from '@/lib/edit-steps'
import { changeWords, historyDetail, type HistoryStep, versionsOf } from '@/lib/edit-words'
import { formatCount } from '@/lib/format'
import { type EditState, sameState, stateOf, UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'

import { EditPreview } from './edit-preview'
import type { PreviewSource } from './use-preview-source'

/**
 * Every state of the photo, the newest first: the steps since it was opened, how it was opened unless that was saved,
 * all that was ever saved with the steps that led to it, and the original.
 */
export function EditHistory({
  assetId,
  source,
  session,
  onStep,
  onEdit,
}: {
  assetId: string
  source: PreviewSource
  session: Session
  /** Goes to a step since the photo was opened. */
  onStep: (index: number) => void
  /** Goes to a saved state. */
  onEdit: (state: EditState) => void
}) {
  const history = useQuery(editHistoryQuery(assetId))
  const { size } = source
  const versions = versionsOf(history.data?.entries ?? [], size)
  const opened = stateOf(session.steps[0].draft, size)
  const steps = stepsOf(session, source)
  // What the photo was opened with is the first step at the same time.
  const newest = versions.at(-1)
  const isOpened = (state: EditState, last: boolean) => last && sameState(state, opened)
  const saved = (state: EditState, last: boolean) => () => (isOpened(state, last) ? onStep(0) : onEdit(state))
  const isCurrent = (state: EditState, last: boolean) => session.at === 0 && isOpened(state, last)
  const original = { edit: UNEDITED }
  // Left out until it is known whether that was saved, which it is not while it waits to be sent.
  const showsOpened = !history.isPending && (history.isError || !sameState(newest ?? original, opened))

  return (
    <div className="flex flex-col gap-4">
      {(steps.length > 0 || showsOpened) && (
        <HistoryPart name={m.history_now()}>
          {steps
            .map((step, index) => (
              <State
                key={index}
                source={source}
                step={step}
                current={session.at === index + 1}
                onChoose={() => onStep(index + 1)}
              />
            ))
            .toReversed()}
          {showsOpened && (
            <State
              source={source}
              step={{ ...opened, title: m.history_opened() }}
              current={session.at === 0}
              onChoose={() => onStep(0)}
            />
          )}
        </HistoryPart>
      )}
      {history.isError ? (
        <LoadError error={history.error} onRetry={() => void history.refetch()} />
      ) : history.isPending ? (
        <Skeleton role="status" aria-label={m.ui_loading()} className="h-32" />
      ) : (
        <HistoryPart name={m.history_saved()}>
          {versions
            .map((version) => (
              <State
                key={version.entry.id}
                source={source}
                step={version}
                detail={historyDetail(version.entry)}
                current={isCurrent(version, version === newest)}
                onChoose={saved(version, version === newest)}
              >
                {version.steps.length > 0 && <Steps source={source} steps={version.steps} onEdit={onEdit} />}
              </State>
            ))
            .toReversed()}
          <State
            source={source}
            step={{ title: m.history_original(), ...original }}
            current={isCurrent(original, newest === undefined)}
            onChoose={saved(original, newest === undefined)}
          />
        </HistoryPart>
      )}
    </div>
  )
}

/** The steps since the photo was opened, in words. */
const stepsOf = ({ steps }: Session, { size }: PreviewSource): HistoryStep[] =>
  steps.slice(1).map(({ draft }, index) => {
    const state = stateOf(draft, size)
    return { ...state, title: changeWords(stateOf(steps[index].draft, size), state, size) }
  })

function State({
  source,
  step: { title, edit },
  detail,
  current,
  onChoose,
  children,
}: {
  source: PreviewSource
  step: HistoryStep
  detail?: string
  current: boolean
  onChoose: () => void
  children?: ReactNode
}) {
  return (
    <HistoryState
      title={title}
      detail={detail}
      picture={<EditPreview source={source} edit={edit} className="size-11 shrink-0 rounded-md" />}
      current={current}
      onChoose={onChoose}
    >
      {children}
    </HistoryState>
  )
}

function Steps({
  source,
  steps,
  onEdit,
}: {
  source: PreviewSource
  steps: readonly HistoryStep[]
  onEdit: (state: EditState) => void
}) {
  return (
    <Collapsible className="pl-14">
      <CollapsibleTrigger
        render={<Button variant="ghost" size="sm" className="group px-2 text-xs text-muted-foreground" />}
      >
        {m.history_steps({ count: steps.length, shown: formatCount(steps.length) })}
        <ChevronDownIcon className="transition-transform group-data-panel-open:rotate-180 motion-reduce:transition-none" />
      </CollapsibleTrigger>
      <CollapsibleContent render={<ol />} className="flex flex-col">
        {steps
          .map((step, index) => (
            <State key={index} source={source} step={step} current={false} onChoose={() => onEdit(step)} />
          ))
          .toReversed()}
      </CollapsibleContent>
    </Collapsible>
  )
}
