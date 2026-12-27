import { useEffect, useRef, useState } from 'react'

interface Made<Wanted, Result> {
  wanted: Wanted
  result: Result
}

/**
 * What `make` makes of the last thing `wanted`, which it is until that is done. It makes one after the other and skips
 * all but the last of those that came meanwhile, so that something which is dragged is followed as fast as may be.
 * `make` has to stay the same, gets what it made before and must not fail.
 */
export function useFollowing<Wanted extends object, Result>(
  wanted: Wanted | undefined,
  make: (wanted: Wanted, last: Made<Wanted, Result> | undefined) => Promise<Result>,
): Made<Wanted, Result> | undefined {
  const [made, setMade] = useState<Made<Wanted, Result>>()
  const latest = useRef<Wanted>(undefined)
  const last = useRef<Made<Wanted, Result>>(undefined)
  const busy = useRef(false)

  useEffect(() => {
    latest.current = wanted
    const follow = async () => {
      if (busy.current) return
      busy.current = true
      while (latest.current !== undefined && latest.current !== last.current?.wanted) {
        const now = latest.current
        last.current = { wanted: now, result: await make(now, last.current) }
        if (latest.current !== undefined) setMade(last.current)
      }
      busy.current = false
    }
    void follow()
    return () => {
      latest.current = undefined
    }
  }, [wanted, make])

  return made
}
