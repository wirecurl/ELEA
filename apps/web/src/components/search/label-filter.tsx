import { useQuery } from '@tanstack/react-query'
import { ListFilterPlusIcon, XIcon } from 'lucide-react'
import { useId } from 'react'

import { ChipsField } from '@/components/chips-field'
import { IconButton } from '@/components/icon-button'
import { KeywordsMatchToggle, StarsFilter } from '@/components/label-filters'
import { Button } from '@/components/ui/button'
import { Field, FieldLabel } from '@/components/ui/field'
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from '@/components/ui/popover'
import { keywordsQuery } from '@/lib/api/endpoints'
import { formatChoice, formatList } from '@/lib/format'
import { keywordOptions } from '@/lib/keywords'
import { MAX_SEARCHED, type SearchOf } from '@/lib/search'
import { m } from '@/paraglide/messages'

type Labels = Pick<SearchOf, 'rating' | 'unrated' | 'keywords' | 'keywordsMatch'>

/** The stars and keywords that narrow a search: an icon leads to them, and those set stand beside it. */
export function LabelFilter({ search, onChange }: { search: SearchOf; onChange: (labels: Labels) => void }) {
  const { rating, unrated, keywords, keywordsMatch } = search
  const stars = unrated ? m.rating_none() : rating !== undefined && m.rating_from({ count: rating })
  // "and" and "or" say which of the two it is.
  const named = keywords && (keywordsMatch === 'any' ? formatChoice(keywords) : formatList(keywords))
  return (
    <>
      <Popover>
        <PopoverTrigger
          render={
            <IconButton variant="outline" size="icon-sm" label={m.search_more_filters()}>
              <ListFilterPlusIcon />
            </IconButton>
          }
        />
        <PopoverContent align="start" className="w-80 max-w-[calc(100vw-2rem)]">
          <PopoverTitle>{m.info_labels()}</PopoverTitle>
          <StarsFilter
            rating={rating}
            unrated={unrated ?? false}
            onChange={(stars) => onChange({ rating: stars.rating, unrated: stars.unrated || undefined })}
          />
          <Keywords search={search} onChange={onChange} />
        </PopoverContent>
      </Popover>
      {stars && <SetFilter label={stars} onRemove={() => onChange({ rating: undefined, unrated: undefined })} />}
      {named && (
        <SetFilter label={named} onRemove={() => onChange({ keywords: undefined, keywordsMatch: undefined })} />
      )}
    </>
  )
}

function Keywords({ search, onChange }: { search: SearchOf; onChange: (labels: Labels) => void }) {
  const id = useId()
  const used = useQuery(keywordsQuery).data ?? []
  const chosen = search.keywords ?? []
  return (
    <Field>
      <FieldLabel htmlFor={id}>{m.keywords()}</FieldLabel>
      <ChipsField
        id={id}
        options={keywordOptions(used, chosen)}
        chosen={chosen.map((name) => ({ value: name, label: name }))}
        limit={MAX_SEARCHED}
        placeholder={m.smart_keywords_pick()}
        more={m.smart_add()}
        empty={m.keywords_empty()}
        onChange={(names) =>
          onChange({
            keywords: names.length > 0 ? names : undefined,
            keywordsMatch: names.length > 1 ? search.keywordsMatch : undefined,
          })
        }
      />
      {chosen.length > 1 && (
        <KeywordsMatchToggle
          match={search.keywordsMatch ?? 'all'}
          onChange={(match) => onChange({ keywordsMatch: match === 'any' ? 'any' : undefined })}
        />
      )}
    </Field>
  )
}

/** A filter that is set, which pressing it takes away. */
function SetFilter({ label, onRemove }: { label: string; onRemove: () => void }) {
  return (
    <Button
      variant="secondary"
      size="sm"
      className="max-w-64"
      aria-label={m.search_remove_filter({ filter: label })}
      onClick={onRemove}
    >
      <span className="truncate">{label}</span>
      <XIcon data-icon="inline-end" />
    </Button>
  )
}
