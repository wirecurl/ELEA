import { cn } from 'cn'
import { UserIcon } from 'lucide-react'
import { useState } from 'react'

import { faceUrl } from '@/lib/api/endpoints'
import type { FacePlace } from '@/lib/api/schema.gen'

/**
 * A face cut out of its photo, round, or a silhouette while there is none to show. `className` sets its size; with
 * its `place` it is cut out anew once its frame is moved.
 */
export function Face({
  id,
  place,
  className,
}: {
  id: string | null | undefined
  place?: FacePlace
  className: string
}) {
  const [failed, setFailed] = useState<string>()
  const url = id == null ? undefined : faceUrl(id, place)
  return (
    <span
      className={cn(
        'flex aspect-square shrink-0 items-center justify-center overflow-hidden rounded-full bg-muted text-muted-foreground',
        className,
      )}
    >
      {url !== undefined && failed !== url ? (
        <img
          src={url}
          alt=""
          loading="lazy"
          decoding="async"
          draggable={false}
          onError={() => setFailed(url)}
          className="size-full object-cover"
        />
      ) : (
        <UserIcon aria-hidden className="size-1/2" />
      )}
    </span>
  )
}
