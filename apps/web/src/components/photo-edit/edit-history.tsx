import { useQuery } from '@tanstack/react-query'
import { BookmarkCheckIcon, BookmarkIcon, ChevronDownIcon } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { HistoryPart, HistoryState } from '@/components/history-list'
import { IconButton } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
import { Button } from '@/components/ui/button'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { Skeleton } from '@/components/ui/skeleton'
import { editHistoryQuery } from '@/lib/api/endpoints'
import type { Session } from '@/lib/edit-steps'
import { changeWords, historyDetail, type HistoryStep, versionsOf } from '@/lib/edit-words'
import { formatCount } from '@/lib/format'
import type { PhotoVersion } from '@/lib/api/schema.gen'
import { type EditState, sameEdit, sameState, stateOf, UNEDITED } from '@/lib/photo-edit'
import { versionOf } from '@/lib/versions'
import { m } from '@/paraglide/messages'

import { EditPreview } from './edit-preview'
import { usePhotoVersions } from './use-photo-versions'
import type { PreviewSource } from './use-preview-source'
import { KeepVersionDialog } from './version-dialog'

/**
 * Every state of the photo, the newest first: the steps since it was opened, how it was opened unless that was saved,
 * all that was ever saved with the steps that led to it, and the original. What was saved can be kept under a name.
 */
export function EditHistory({
  assetId,
  source,
  session,
  kept,
  onStep,
  onEdit,
}: {
  assetId: string
  source: PreviewSource
  session: Session
  /** The versions of the photo; missing when its server knows none. */
  kept: readonly PhotoVersion[] | undefined
  /** Goes to a step since the photo was opened. */
  onStep: (index: number) => void
  /** Goes to a saved state. */
  onEdit: (state: EditState) => void
}) {
  const history = useQuery(editHistoryQuery(assetId))
  const { size } = source
  const names = usePhotoVersions(assetId)
  const [naming, setNaming] = useState<EditState>()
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
            .map((version) => {
              const named = kept && versionOf(kept, version)
              const detail = historyDetail(version.entry)
              return (
                <State
                  key={version.entry.id}
                  source={source}
                  step={named ? { ...version, title: named.name } : version}
                  detail={named ? `${version.title} · ${detail}` : detail}
                  current={isCurrent(version, version === newest)}
                  onChoose={saved(version, version === newest)}
                  action={
                    kept &&
                    !sameEdit(version.edit, UNEDITED) && (
                      <IconButton
                        label={named ? m.version_drop() : m.version_keep()}
                        disabled={names.pending}
                        focusableWhenDisabled
                        className={named ? 'text-primary' : 'text-muted-foreground'}
                        onClick={() => (named ? void names.drop(named) : setNaming(version))}
                      >
                        {named ? <BookmarkCheckIcon /> : <BookmarkIcon />}
                      </IconButton>
                    )
                  }
                >
                  {version.steps.length > 0 && <Steps source={source} steps={version.steps} onEdit={onEdit} />}
                </State>
              )
            })
            .toReversed()}
          <State
            source={source}
            step={{ title: m.history_original(), ...original }}
            current={isCurrent(original, newest === undefined)}
            onChoose={saved(original, newest === undefined)}
          />
        </HistoryPart>
      )}
      <KeepVersionDialog
        state={naming}
        versions={kept ?? []}
        onClose={() => setNaming(undefined)}
        onKeep={async (name) => {
          if (naming) await names.keep(name, naming)
        }}
      />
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
  action,
  children,
}: {
  source: PreviewSource
  step: HistoryStep
  detail?: string
  current: boolean
  onChoose: () => void
  action?: ReactNode
  children?: ReactNode
}) {
  return (
    <HistoryState
      title={title}
      detail={detail}
      picture={<EditPreview source={source} edit={edit} className="size-11 shrink-0 rounded-md" />}
      current={current}
      onChoose={onChoose}
      action={action}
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
