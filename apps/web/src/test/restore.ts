import type { Restore } from '@/lib/api/schema.gen'

/** What the server says about restoring while nothing was restored since it started. */
export const idle: Restore = {
  state: 'idle',
  snapshot: null,
  checked: 0,
  toCheck: 0,
  savedAs: null,
  changes: null,
  missing: 0,
  secretsSealed: false,
  error: null,
  finishedAt: null,
}
