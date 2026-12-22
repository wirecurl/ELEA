import { type InfiniteData, useInfiniteQuery } from '@tanstack/react-query'
import { createFileRoute, useNavigate } from '@tanstack/react-router'
import { CopyIcon } from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'

import { CompareView } from '@/components/duplicates/compare-view'
import { DuplicateGroup } from '@/components/duplicates/duplicate-group'
import type { Choice } from '@/components/duplicates/use-decision'
import { LoadError } from '@/components/load-error'
import { PagePlaceholder } from '@/components/page-placeholder'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { duplicatesQuery } from '@/lib/api/endpoints'
import type { DuplicateGroup as Group, DuplicatePage } from '@/lib/api/schema.gen'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/duplicates')({
  staticData: { title: m.nav_duplicates },
  /** `group` opens that group in the comparison. */
  validateSearch: (search): { group?: string } => (typeof search.group === 'string' ? { group: search.group } : {}),
  component: Duplicates,
})

/** The loaded groups in order, each once: resolving groups can move one up into the page before. */
function groupsOf(data: InfiniteData<DuplicatePage, number> | undefined): Group[] {
  const groups = new Map<string, Group>()
  for (const page of data?.pages ?? []) {
    for (const group of page.groups) if (!groups.has(group.id)) groups.set(group.id, group)
  }
  return [...groups.values()]
}

function Duplicates() {
  const duplicates = useInfiniteQuery(duplicatesQuery)
  const { group: open } = Route.useSearch()
  const navigate = useNavigate({ from: Route.fullPath })
  const [choices, setChoices] = useState<Record<string, Choice>>({})
  const shown = useRef(open)
  // The position of a group decided with none loaded after it; once the list reloads, the next one has moved up there.
  const decidedAt = useRef<number>(undefined)
  const list = useMemo(() => groupsOf(duplicates.data), [duplicates.data])
  const index = open ? list.findIndex((group) => group.id === open) : -1
  const show = (id: string | undefined, replace = false) =>
    void navigate({ search: id ? { group: id } : {}, replace, resetScroll: false })
  const choose = (id: string) => (change: Choice) =>
    setChoices((current) => ({ ...current, [id]: { ...current[id], ...change } }))

  const loadMore = async () => {
    const result = await duplicates.fetchNextPage({ cancelRefetch: false })
    if (result.isFetchNextPageError) toastError(result.error)
    return groupsOf(result.data)
  }
  const forward = async (from: string) => {
    const loaded = await loadMore()
    const following = loaded[loaded.findIndex((group) => group.id === from) + 1]
    // The user may have moved on while the page loaded.
    if (following && shown.current === from) show(following.id, true)
  }

  useEffect(() => {
    shown.current = open
  }, [open])

  // A group resolved elsewhere, or one that no longer exists, closes its comparison; one the user decided gives way
  // to the group that took its place, else the one before.
  useEffect(() => {
    if (!duplicates.data || !open || index >= 0) return
    const at = decidedAt.current
    decidedAt.current = undefined
    const following = at === undefined ? undefined : (list[at] ?? list[at - 1])
    void navigate({ search: following ? { group: following.id } : {}, replace: true, resetScroll: false })
  }, [duplicates.data, list, open, index, navigate])

  if (duplicates.isPending) {
    return (
      <div className="flex w-full max-w-5xl flex-col gap-6 pt-2">
        <Skeleton className="h-96 rounded-4xl" />
      </div>
    )
  }
  if (duplicates.isError && !duplicates.isFetchNextPageError) {
    return (
      <div className="w-full max-w-5xl pt-2">
        <LoadError error={duplicates.error} onRetry={() => void duplicates.refetch()} />
      </div>
    )
  }
  const [first] = duplicates.data.pages
  if (!first || list.length === 0) {
    return (
      <PagePlaceholder
        icon={CopyIcon}
        title={m.duplicates_empty_title()}
        description={m.duplicates_empty_description()}
      />
    )
  }
  const { trashDays } = first
  const current = list[index]
  const previous = list[index - 1]
  const next = list[index + 1]
  return (
    <div className="flex w-full max-w-5xl flex-col gap-6 pt-2">
      {list.map((group) => (
        <DuplicateGroup
          key={group.id}
          group={group}
          trashDays={trashDays}
          onCompare={() => show(group.id)}
          choice={choices[group.id] ?? {}}
          onChoose={choose(group.id)}
        />
      ))}
      {duplicates.hasNextPage && (
        <Button
          variant="outline"
          className="self-center"
          disabled={duplicates.isFetchingNextPage}
          onClick={() => void loadMore()}
        >
          {m.duplicates_more()}
        </Button>
      )}
      {current && (
        <CompareView
          key={current.id}
          group={current}
          trashDays={trashDays}
          position={{ index: index + 1, count: list.length, more: duplicates.hasNextPage }}
          onPrevious={previous && (() => show(previous.id, true))}
          onNext={
            next ? () => show(next.id, true) : duplicates.hasNextPage ? () => void forward(current.id) : undefined
          }
          onDecided={() => {
            if (next) show(next.id, true)
            else decidedAt.current = index
          }}
          onClose={() => show(undefined)}
          choice={choices[current.id] ?? {}}
          onChoose={choose(current.id)}
        />
      )}
    </div>
  )
}
