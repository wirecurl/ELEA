import type { Trip } from '@/lib/api/schema.gen'

/** A trip to Nice from May 15 to 17, 2024. */
export const tripOf = (trip: Partial<Trip> = {}): Trip => ({
  id: '01890a5d-ac96-7abc-8def-000000000001',
  name: null,
  hidden: false,
  destination: { kind: 'city', name: 'Nice', de: 'Nizza' },
  parts: [{ contributorId: 'me', from: '2024-05-15T12:00:00.000000000', to: '2024-05-17T16:00:00.000000000' }],
  assetCount: 2,
  coverAssetId: 'a',
  coverThumbhash: null,
  ...trip,
})
