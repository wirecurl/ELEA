import { cn } from 'cn'
import { UserIcon } from 'lucide-react'
import { useState } from 'react'

import { faceUrl } from '@/lib/api/endpoints'

/**
 * A face cut out of its photo, round, or a silhouette while there is none to show. `className` sets its size;
 * another `version` asks for it again.
 */
export function Face({
  id,
  version,
  className,
}: {
  id: string | null | undefined
  version?: string
  className: string
}) {
  const [failed, setFailed] = useState<string>()
  const url = id == null ? undefined : faceUrl(id, version)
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
