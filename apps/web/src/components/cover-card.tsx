import { Link, type LinkProps } from '@tanstack/react-router'

import { Thumbnail } from '@/components/timeline/thumbnail'

/** The columns of a page of covers. */
export const COVER_GRID = 'grid grid-cols-2 gap-x-4 gap-y-6 sm:grid-cols-3 lg:grid-cols-4 2xl:grid-cols-6'

/** Photos that belong together, as one of them over their name in a list. */
export function CoverCard({
  link,
  cover,
  thumbhash,
  name,
  detail,
}: {
  link: LinkProps
  cover: string
  thumbhash?: string | null
  name: string
  detail: string
}) {
  return (
    <li>
      <Link
        {...link}
        className="flex flex-col gap-2 rounded-2xl outline-none focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
      >
        <span className="relative aspect-square overflow-hidden rounded-2xl bg-muted">
          <Thumbnail id={cover} version={thumbhash} lazy />
        </span>
        <span className="flex min-w-0 flex-col px-1">
          <span className="truncate font-medium">{name}</span>
          <span className="truncate text-sm text-muted-foreground">{detail}</span>
        </span>
      </Link>
    </li>
  )
}
