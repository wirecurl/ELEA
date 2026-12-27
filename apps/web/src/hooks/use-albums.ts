import { useQuery } from '@tanstack/react-query'

import { albumsQuery, knownAlbumsQuery } from '@/lib/api/endpoints'

/** The user's albums. Those not `counted` get their count as soon as the server knows it. */
export function useAlbums(enabled = true) {
  const all = useQuery({ ...albumsQuery, enabled })
  const known = useQuery({ ...knownAlbumsQuery, enabled: enabled && all.isPending })
  const data = all.data ?? known.data
  return { data, isLoading: all.isLoading && !data, isError: all.isError, error: all.error, refetch: all.refetch }
}
