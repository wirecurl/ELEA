import { StarOffIcon } from 'lucide-react'

import { MatchToggle } from '@/components/match-toggle'
import { StarPicker } from '@/components/star-rating'
import { Field, FieldTitle } from '@/components/ui/field'
import { Toggle } from '@/components/ui/toggle'
import type { KeywordsMatch } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

/** How many stars photos have at least, or that they have none. */
export function StarsFilter({
  rating,
  unrated,
  onChange,
}: {
  rating: number | undefined
  unrated: boolean
  onChange: (stars: { rating: number | undefined; unrated: boolean }) => void
}) {
  return (
    <Field>
      <FieldTitle>{m.smart_rating()}</FieldTitle>
      <div className="flex flex-wrap items-center gap-2">
        <StarPicker
          label={m.smart_rating()}
          rating={rating}
          onChange={(next) => onChange({ rating: next, unrated: false })}
        />
        <Toggle
          variant="outline"
          size="sm"
          pressed={unrated}
          onPressedChange={(pressed) => onChange({ rating: undefined, unrated: pressed })}
        >
          <StarOffIcon data-icon="inline-start" />
          {m.rating_none()}
        </Toggle>
      </div>
    </Field>
  )
}

/** Whether photos have all of several keywords or any of them. */
export function KeywordsMatchToggle(props: { match: KeywordsMatch; onChange: (match: KeywordsMatch) => void }) {
  return <MatchToggle label={m.keywords_match()} names={{ all: m.keywords_all(), any: m.keywords_any() }} {...props} />
}
