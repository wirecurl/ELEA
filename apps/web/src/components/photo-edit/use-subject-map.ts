import { useEffect, useState } from 'react'

import { findSubject, type Source } from '@/lib/color/painter'
import type { SubjectMap } from '@/lib/color/subject'

/** Where the subject in `map` is in a picture of the photo, once that is found. */
export function useSubjectMap(
  image: Source | undefined,
  assetId: string,
  map: string | undefined,
): SubjectMap | undefined {
  const [found, setFound] = useState<{ image: Source; map: string; subject: SubjectMap }>()
  useEffect(() => {
    if (!image || map === undefined) return
    let isWanted = true
    findSubject(image, assetId, map).then(
      (subject) => isWanted && setFound({ image, map, subject }),
      // The photo says that it is missing.
      () => undefined,
    )
    return () => {
      isWanted = false
    }
  }, [image, assetId, map])
  return found?.image === image && found?.map === map ? found?.subject : undefined
}
