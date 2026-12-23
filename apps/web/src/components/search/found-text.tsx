import type { TileNote } from '@/components/timeline/tile'
import type { FoundText } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

/** Why a photo was found by its text, with the words found standing out. */
export function foundNote({ rows }: FoundText): TileNote {
  const text = rows.map(({ parts }) => parts.map((part) => part.text).join('')).join(' · ')
  return {
    label: m.search_found_text({ text }),
    shown: (
      <>
        {m.search_found_text({ text: '' })}
        {rows.map(({ parts }, row) => (
          <span key={row}>
            {row > 0 && ' · '}
            {parts.map(({ text: part, found }, index) =>
              found ? (
                <mark key={index} className="bg-transparent font-bold text-found">
                  {part}
                </mark>
              ) : (
                part
              ),
            )}
          </span>
        ))}
      </>
    ),
  }
}
