import { useQuery } from '@tanstack/react-query'
import { createFileRoute, useNavigate } from '@tanstack/react-router'
import { CopyIcon } from 'lucide-react'
import { useEffect, useState } from 'react'

import { CompareView } from '@/components/duplicates/compare-view'
import { DuplicateGroup } from '@/components/duplicates/duplicate-group'
import type { Choice } from '@/components/duplicates/use-decision'
import { LoadError } from '@/components/load-error'
import { PagePlaceholder } from '@/components/page-placeholder'
import { Skeleton } from '@/components/ui/skeleton'
import { duplicatesQuery } from '@/lib/api/endpoints'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/duplicates')({
  staticData: { title: m.nav_duplicates },
  /** `group` opens that group in the comparison. */
  validateSearch: (search): { group?: string } => (typeof search.group === 'string' ? { group: search.group } : {}),
  component: Duplicates,
})

function Duplicates() {
  const duplicates = useQuery(duplicatesQuery)
  const { group: open } = Route.useSearch()
  const navigate = useNavigate({ from: Route.fullPath })
  const [choices, setChoices] = useState<Record<string, Choice>>({})
  const choose = (id: string) => (change: Choice) =>
    setChoices((current) => ({ ...current, [id]: { ...current[id], ...change } }))
  const groups = duplicates.data?.groups
  const index = groups && open ? groups.findIndex((group) => group.id === open) : -1
  const show = (id: string | undefined, replace = false) =>
    void navigate({ search: id ? { group: id } : {}, replace, resetScroll: false })

  // A group resolved elsewhere, or one that no longer exists, closes its comparison.
  useEffect(() => {
    if (groups && open && index < 0) void navigate({ search: {}, replace: true, resetScroll: false })
  }, [groups, open, index, navigate])

  if (duplicates.isPending) {
    return (
      <div className="flex w-full max-w-5xl flex-col gap-6 pt-2">
        <Skeleton className="h-96 rounded-4xl" />
      </div>
    )
  }
  if (duplicates.isError) {
    return (
      <div className="w-full max-w-5xl pt-2">
        <LoadError error={duplicates.error} onRetry={() => void duplicates.refetch()} />
      </div>
    )
  }
  const { hasMore, trashDays } = duplicates.data
  const list = duplicates.data.groups
  if (list.length === 0) {
    return (
      <PagePlaceholder
        icon={CopyIcon}
        title={m.duplicates_empty_title()}
        description={m.duplicates_empty_description()}
      />
    )
  }
  const current = list[index]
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
      {hasMore && <p className="text-center text-sm text-muted-foreground">{m.duplicates_more()}</p>}
      {current && (
        <CompareView
          key={current.id}
          group={current}
          trashDays={trashDays}
          position={{ index: index + 1, count: list.length }}
          previous={list[index - 1]?.id}
          next={list[index + 1]?.id}
          onShow={(id) => show(id, true)}
          onClose={() => show(undefined)}
          choice={choices[current.id] ?? {}}
          onChoose={choose(current.id)}
        />
      )}
    </div>
  )
}
