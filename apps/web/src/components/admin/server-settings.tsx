import { useQuery } from '@tanstack/react-query'
import type { ReactNode } from 'react'

import { LoadError } from '@/components/load-error'
import { Skeleton } from '@/components/ui/skeleton'
import { settingsQuery } from '@/lib/api/endpoints'
import type { Settings } from '@/lib/api/schema.gen'

/** Shows `children` with the saved server settings once they are loaded, or why they could not be. */
export function ServerSettings({ children }: { children: (saved: Settings) => ReactNode }) {
  const settings = useQuery(settingsQuery)
  if (settings.isPending) return <Skeleton className="h-28" />
  if (settings.isError) return <LoadError error={settings.error} onRetry={() => void settings.refetch()} />
  return children(settings.data)
}
