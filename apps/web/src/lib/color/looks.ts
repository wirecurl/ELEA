import type { Adjustments } from '@/lib/api/schema.gen'

import looks from '../../../../../crates/color/looks.json'

/** The settings of the built-in looks by their keys, in the order they are offered in. */
export const BUILT_IN_LOOKS: ReadonlyMap<string, Adjustments> = new Map(Object.entries<Adjustments>(looks))
