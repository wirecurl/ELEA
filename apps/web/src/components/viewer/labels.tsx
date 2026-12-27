import { useQuery } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { PencilIcon } from 'lucide-react'
import { Fragment, useId } from 'react'

import { ChipsField } from '@/components/chips-field'
import { IconButton } from '@/components/icon-button'
import { StarPicker, Stars } from '@/components/star-rating'
import { Field, FieldLabel } from '@/components/ui/field'
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from '@/components/ui/popover'
import { keywordsQuery } from '@/lib/api/endpoints'
import type { Asset } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import { isSameKeyword, keywordOf, keywordOptions, MAX_KEYWORDS } from '@/lib/keywords'
import { m } from '@/paraglide/messages'

/** The stars of a photo and its keywords, each of which leads to the others that have it. */
export function Labels({ asset: { rating, keywords } }: { asset: Asset }) {
  if (rating == null && keywords.length === 0) {
    return <span className="text-muted-foreground">{m.labels_none()}</span>
  }
  return (
    <>
      {rating != null && <Stars rating={rating} />}
      {keywords.length > 0 && (
        <p className="[overflow-wrap:anywhere]">
          {keywords.map((name, index) => (
            <Fragment key={name}>
              {index > 0 && ', '}
              <Link
                to="/search"
                search={{ keywords: [name] }}
                className="rounded-sm underline-offset-2 outline-none hover:underline focus-visible:ring-3 focus-visible:ring-ring"
              >
                {name}
              </Link>
            </Fragment>
          ))}
        </p>
      )}
    </>
  )
}

/** The button that opens the stars and keywords to change. Each change counts at once. */
export function LabelsEditor({ asset }: { asset: Asset }) {
  return (
    <Popover>
      <PopoverTrigger
        render={
          <IconButton size="icon-sm" label={m.labels_edit()}>
            <PencilIcon />
          </IconButton>
        }
      />
      <PopoverContent align="end" className="w-80 max-w-[calc(100vw-2rem)]">
        <PopoverTitle>{m.info_labels()}</PopoverTitle>
        <LabelsForm asset={asset} />
      </PopoverContent>
    </Popover>
  )
}

function LabelsForm({ asset }: { asset: Asset }) {
  const id = useId()
  const command = useCommand()
  const used = useQuery(keywordsQuery).data ?? []
  const { rating, keywords } = asset
  const options = keywordOptions(used, keywords)
  const change = (next: string[]) => {
    const add = next.filter((name) => !keywords.includes(name))
    const remove = keywords.filter((name) => !next.includes(name))
    if (add.length > 0 || remove.length > 0) {
      command.mutate({ type: 'changeKeywords', assetIds: [asset.id], add, remove })
    }
  }
  return (
    <>
      <StarPicker
        label={m.rating()}
        rating={rating ?? undefined}
        onChange={(next) => command.mutate({ type: 'setRating', assetIds: [asset.id], rating: next ?? null })}
      />
      <Field>
        <FieldLabel htmlFor={id}>{m.keywords()}</FieldLabel>
        <ChipsField
          id={id}
          options={options}
          chosen={keywords.map((name) => ({ value: name, label: name }))}
          limit={MAX_KEYWORDS}
          placeholder={m.smart_add()}
          more={m.smart_add()}
          empty={m.keywords_empty()}
          create={(typed) => {
            const name = keywordOf(typed)
            if (name === undefined || options.some(({ label }) => isSameKeyword(label, name))) return undefined
            return { value: name, label: name }
          }}
          removeLabel={(name) => m.keyword_remove({ name })}
          onChange={change}
        />
      </Field>
    </>
  )
}
