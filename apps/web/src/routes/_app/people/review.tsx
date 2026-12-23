import { useQuery } from '@tanstack/react-query'
import { createFileRoute, Link, useNavigate } from '@tanstack/react-router'
import { CircleCheckIcon } from 'lucide-react'

import { BackButton } from '@/components/people/back-button'
import { AlikeQuestion, FacesQuestion } from '@/components/people/suggestions'
import { LoadError } from '@/components/load-error'
import { PagePlaceholder } from '@/components/page-placeholder'
import { ScopeSwitch } from '@/components/timeline/scope-switch'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { librariesQuery, peopleSuggestionsQuery } from '@/lib/api/endpoints'
import { searchOf, validatePhotosSearch } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

/** What the server is not sure about, for the user to say. */
export const Route = createFileRoute('/_app/people/review')({
  staticData: { title: m.nav_people },
  validateSearch: validatePhotosSearch,
  component: Review,
})

function Review() {
  const scope = Route.useSearch({ select: (search) => search.scope ?? 'all' })
  const navigate = useNavigate()
  const libraries = useQuery(librariesQuery)
  const suggestions = useQuery(peopleSuggestionsQuery(scope))
  const byId = new Map(suggestions.data?.people.map((person) => [person.id, person]))

  let content
  if (suggestions.isError) {
    content = <LoadError error={suggestions.error} onRetry={() => void suggestions.refetch()} />
  } else if (suggestions.isPending) {
    content = <Skeleton role="status" aria-label={m.ui_loading()} className="h-64" />
  } else if (suggestions.data.faces.length + suggestions.data.alike.length === 0) {
    content = (
      <PagePlaceholder
        icon={CircleCheckIcon}
        title={m.people_reviewed_title()}
        description={m.people_reviewed_description()}
        action={
          <Button variant="outline" nativeButton={false} render={<Link to="/people" search={searchOf(scope)} />}>
            {m.person_back()}
          </Button>
        }
      />
    )
  } else {
    content = (
      <div className="flex w-full max-w-4xl flex-col gap-4">
        {suggestions.data.alike.map((pair) => {
          const [one, other] = [byId.get(pair.personId), byId.get(pair.otherId)]
          return one && other && <AlikeQuestion key={`${one.id}:${other.id}`} one={one} other={other} />
        })}
        {suggestions.data.faces.map((suggested) => {
          const person = byId.get(suggested.personId)
          return person && <FacesQuestion key={person.id} person={person} suggested={suggested} />
        })}
      </div>
    )
  }

  return (
    <div className="flex flex-1 flex-col gap-4 pt-1">
      <div className="flex items-center gap-2">
        <BackButton scope={scope} />
        <div className="min-w-0 flex-1">
          <h2 className="text-headline">{m.people_review_title()}</h2>
          <p className="text-sm text-pretty text-muted-foreground">{m.people_review_description()}</p>
        </div>
      </div>
      {libraries.data?.some((library) => library.kind === 'shared') && (
        <ScopeSwitch
          scope={scope}
          onChange={(next) => void navigate({ to: '/people/review', search: searchOf(next) })}
        />
      )}
      {content}
    </div>
  )
}
