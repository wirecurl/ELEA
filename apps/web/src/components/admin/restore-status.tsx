import { useQuery, useQueryClient } from '@tanstack/react-query'
import { CircleAlertIcon, CircleCheckIcon } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'

import { GoBackDialog } from '@/components/admin/go-back-dialog'
import { RestoreProgress } from '@/components/restore-progress'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { restoreQuery, snapshotsQuery } from '@/lib/api/endpoints'
import { codeMessage } from '@/lib/api/errors'
import { formatExactTime } from '@/lib/format'
import { isRestoring } from '@/lib/snapshots'
import { m } from '@/paraglide/messages'

/** How long the result of going back stays on the page. */
const SHOWN_MS = 24 * 60 * 60 * 1000

/** Going back to a snapshot while it runs, and how it ended. Shows nothing when there is nothing to say. */
export function RestoreStatus({ username }: { username: string }) {
  const queryClient = useQueryClient()
  const { data: restore } = useQuery(restoreQuery)
  const snapshots = useQuery(snapshotsQuery).data
  const [undoing, setUndoing] = useState(false)
  const [seenRunning, setSeenRunning] = useState(false)
  const [openedAt] = useState(Date.now)
  const wasRunning = useRef(false)
  const running = isRestoring(restore)
  if (running && !seenRunning) setSeenRunning(true)

  useEffect(() => {
    // It changed what every page shows.
    if (wasRunning.current && !running) void queryClient.invalidateQueries()
    wasRunning.current = running
  }, [queryClient, running])

  // Only a server that started anew has forgotten a restore that ran a moment ago.
  if (seenRunning && restore?.state === 'idle') {
    return (
      <Alert>
        <CircleAlertIcon />
        <AlertTitle>{m.restore_interrupted_title()}</AlertTitle>
        <AlertDescription>{m.restore_interrupted()}</AlertDescription>
      </Alert>
    )
  }
  if (restore === undefined || restore.state === 'idle') return null

  const dateOf = (name: string | null | undefined) => {
    const snapshot = snapshots?.find((candidate) => candidate.name === name)
    return snapshot ? formatExactTime(snapshot.createdAt) : (name ?? '')
  }
  if (running) {
    return (
      <Card>
        <CardContent>
          <RestoreProgress
            restore={restore}
            title={m.restore_running_title({ date: dateOf(restore.snapshot) })}
            hint={m.restore_running_hint()}
          />
        </CardContent>
      </Card>
    )
  }
  if (restore.finishedAt && openedAt - Date.parse(restore.finishedAt) > SHOWN_MS) return null
  if (restore.state === 'failed') {
    return (
      <Alert variant="destructive">
        <CircleAlertIcon />
        <AlertTitle>{m.restore_failed_title()}</AlertTitle>
        <AlertDescription>{codeMessage(restore.error ?? 'internal')}</AlertDescription>
      </Alert>
    )
  }
  const before = snapshots?.find((snapshot) => snapshot.name === restore.savedAs)
  return (
    <Alert role="status">
      <CircleCheckIcon />
      <AlertTitle>{m.restore_done_title({ date: dateOf(restore.snapshot) })}</AlertTitle>
      {before && (
        <AlertDescription className="flex flex-col items-start gap-3">
          {m.restore_done_description()}
          <Button variant="outline" size="sm" className="text-foreground" onClick={() => setUndoing(true)}>
            {m.restore_undo()}
          </Button>
          <GoBackDialog open={undoing} onOpenChange={setUndoing} snapshot={before} username={username} />
        </AlertDescription>
      )}
    </Alert>
  )
}
