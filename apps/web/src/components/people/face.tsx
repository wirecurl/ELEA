import { cn } from 'cn'
import { UserIcon } from 'lucide-react'
import { useState } from 'react'

import { faceUrl } from '@/lib/api/endpoints'

/** A face cut out of its photo, round, or a silhouette while there is none to show. `className` sets its size. */
export function Face({ id, className }: { id: string | null | undefined; className: string }) {
  const [failed, setFailed] = useState<string>()
  return (
    <span
      className={cn(
        'flex aspect-square shrink-0 items-center justify-center overflow-hidden rounded-full bg-muted text-muted-foreground',
        className,
      )}
    >
      {id != null && failed !== id ? (
        <img
          src={faceUrl(id)}
          alt=""
          loading="lazy"
          decoding="async"
          draggable={false}
          onError={() => setFailed(id)}
          className="size-full object-cover"
        />
      ) : (
        <UserIcon aria-hidden className="size-1/2" />
      )}
    </span>
  )
}
