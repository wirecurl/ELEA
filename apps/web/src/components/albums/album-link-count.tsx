import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'

import { LeadingText } from '@/components/leading-text'
import { expiryState } from '@/lib/album-links'
import { albumLinksQuery } from '@/lib/api/endpoints'
import type { Album } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** How many links lead into the user's album, and how many of them no longer do; nothing while there are none. */
export function AlbumLinkCount({ album, onOpen }: { album: Album; onOpen: () => void }) {
  const { data: links = [] } = useQuery(albumLinksQuery(album.id))
  const [now] = useState(() => new Date())
  if (links.length === 0) return null
  const expired = links.filter((link) => expiryState(link, now) === 'expired').length
  return (
    <>
      <span aria-hidden>·</span>
      <LeadingText onClick={onOpen}>
        {[
          m.album_links({ count: links.length, shown: formatCount(links.length) }),
          expired > 0 && m.album_links_expired({ shown: formatCount(expired) }),
        ]
          .filter(Boolean)
          .join(' · ')}
      </LeadingText>
    </>
  )
}
