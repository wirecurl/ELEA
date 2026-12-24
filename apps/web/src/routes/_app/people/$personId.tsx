import { useQuery } from '@tanstack/react-query'
import { createFileRoute, useNavigate } from '@tanstack/react-router'
import { UserXIcon } from 'lucide-react'

import { EntryContextMenu, EntryMenu } from '@/components/entry-menus'
import { LoadError } from '@/components/load-error'
import { PagePlaceholder } from '@/components/page-placeholder'
import { BackButton } from '@/components/people/back-button'
import { Face } from '@/components/people/face'
import { usePersonActions } from '@/components/people/use-person-actions'
import { TimelinePage } from '@/components/timeline/timeline-page'
import { Button } from '@/components/ui/button'
import { isApiError } from '@/lib/api/client'
import { personQuery } from '@/lib/api/endpoints'
import type { PersonSummary } from '@/lib/api/schema.gen'
import { keepScope } from '@/lib/library-scope'
import { personName, photoCount } from '@/lib/people'
import { validatePhotosSearch } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

/** The photos that show a person, which stay in place under the viewer. */
export const Route = createFileRoute('/_app/people/$personId')({
  staticData: { title: m.nav_people },
  // A person belongs to one library; the scope is there for the way back.
  validateSearch: validatePhotosSearch,
  search: { middlewares: [keepScope] },
  component: PersonPage,
})

function PersonPage() {
  const { personId } = Route.useParams()
  const person = useQuery(personQuery(personId))
  if (person.isError) {
    const gone = isApiError(person.error, 'person_not_found') || isApiError(person.error, 'invalid_request')
    return (
      <div className="flex flex-1 flex-col gap-2 pt-1">
        <BackButton />
        {gone ? (
          <PagePlaceholder icon={UserXIcon} title={m.person_gone_title()} description={m.person_gone_description()} />
        ) : (
          <LoadError error={person.error} onRetry={() => void person.refetch()} />
        )}
      </div>
    )
  }
  return (
    <div className="flex flex-1 flex-col gap-2 pt-1">
      {/* As high as the person will be, so the photos do not jump. */}
      <div className="flex min-h-14 items-center gap-2">
        <BackButton />
        {person.data && <PersonHeader key={personId} person={person.data} />}
      </div>
      <TimelinePage of={{ view: 'library', scope: 'all', person: personId }} />
    </div>
  )
}

function PersonHeader({ person }: { person: PersonSummary }) {
  const navigate = useNavigate()
  const actions = usePersonActions(
    person,
    (into) => void navigate({ to: '/people/$personId', params: { personId: into.id }, replace: true }),
  )
  const name = personName(person)
  const groups = [actions.entries]
  return (
    <EntryContextMenu groups={groups} render={<div className="flex min-w-0 flex-1 items-center gap-2" />}>
      <Face id={person.coverFaceId} className="size-14" />
      <div className="min-w-0 flex-1 pl-1">
        <h2 title={name} className="truncate text-headline">
          {name}
        </h2>
        <p className="truncate text-sm text-muted-foreground">
          {[photoCount(person), person.hidden && m.person_is_hidden()].filter(Boolean).join(' · ')}
        </p>
      </div>
      {person.name == null && <Button onClick={actions.rename}>{m.person_add_name()}</Button>}
      <EntryMenu label={m.person_actions({ name })} groups={groups} />
      {actions.dialogs}
    </EntryContextMenu>
  )
}
