import type { ReadSoFar, SearchProgress } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

const inFigures = ({ read, total }: ReadSoFar) => ({ read: formatCount(read), total: formatCount(total) })

/** Whether so much is still to be read that results are likely to lack something: more than one in a hundred. */
const isMuch = ({ read, total }: ReadSoFar) => (total - read) * 100 > total

/** What a search cannot find yet and how far reading it is; nothing once everything is read. */
export function unreadNote({ pictures, texts }: SearchProgress): string | undefined {
  if (!pictures && !texts) return undefined
  return [
    m.search_unread(),
    pictures && m.search_unread_pictures(inFigures(pictures)),
    texts && m.search_unread_texts(inFigures(texts)),
  ]
    .filter(Boolean)
    .join(' ')
}

/** The same beside results, where the last few photos to be read are not worth a word. */
export const unreadNoteOfMany = ({ pictures, texts }: SearchProgress) =>
  unreadNote({
    pictures: pictures && isMuch(pictures) ? pictures : undefined,
    texts: texts && isMuch(texts) ? texts : undefined,
  })
