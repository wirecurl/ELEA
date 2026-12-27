import type { TileNote } from '@/components/timeline/tile'
import type { FoundIn, FoundText } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

const LABELS: Record<FoundIn, (message: { text: string }) => string> = {
  caption: m.search_found_caption,
  fileName: m.search_found_file_name,
  photo: m.search_found_text,
  camera: m.search_found_camera,
}

/** Cut short where the tile is narrow, with the spaces at its ends. */
const CUT = 'min-w-0 shrink overflow-hidden text-ellipsis whitespace-pre'

/**
 * By which text a photo was found and where that is from, with the words found standing out. On a narrow tile what
 * stands around the first of them makes room for it.
 */
export function foundNote({ rows, keyword = [] }: FoundText): TileNote {
  const named = rows.map(({ source, parts }) => ({ label: LABELS[source], parts }))
  const all = keyword.length > 0 ? [...named, { label: m.search_found_keyword, parts: keyword }] : named
  const parts = all.flatMap(({ label, parts: row }, index) => [
    // The name of a source stands before its first row only.
    { text: `${index > 0 ? ' · ' : ''}${all[index - 1]?.label === label ? '' : label({ text: '' })}`, found: false },
    ...row,
  ])
  const before = parts.findIndex((part) => part.found)
  const first = before < 0 ? parts.length : before
  const marked = parts.map(({ text, found }, index) =>
    found ? (
      <mark key={index} className="bg-transparent font-bold text-found">
        {text}
      </mark>
    ) : (
      text
    ),
  )
  return {
    label: parts.map((part) => part.text).join(''),
    shown: (
      <span className="flex">
        <span className={CUT}>{marked.slice(0, first)}</span>
        <span className="max-w-full shrink-0 overflow-hidden text-ellipsis">{marked[first]}</span>
        <span className={CUT}>{marked.slice(first + 1)}</span>
      </span>
    ),
  }
}
