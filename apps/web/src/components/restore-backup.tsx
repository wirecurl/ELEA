import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { CircleAlertIcon, CircleCheckIcon, RefreshCwIcon } from 'lucide-react'
import { type ReactNode, useId, useState } from 'react'

import { RestoreProgress } from '@/components/restore-progress'
import { LoadError } from '@/components/load-error'
import { Step } from '@/components/step'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button, buttonVariants } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Field, FieldContent, FieldDescription, FieldLabel } from '@/components/ui/field'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { backupQuery, restoreBackup, serverInfoQuery } from '@/lib/api/endpoints'
import { codeMessage, errorMessage } from '@/lib/api/errors'
import type { Backup, Restore } from '@/lib/api/schema.gen'
import { formatCount, formatExactTime } from '@/lib/format'
import { isRestoring, describeSnapshot } from '@/lib/snapshots'
import { m } from '@/paraglide/messages'

/** Restores a backup that lies in the data directory of a server nobody has an account on. */
export function RestoreBackup({ token }: { token: string }) {
  const backup = useQuery(backupQuery(token))
  if (backup.data === undefined) {
    return backup.isError ? (
      <LoadError error={backup.error} onRetry={() => void backup.refetch()} />
    ) : (
      <Skeleton className="h-64" />
    )
  }
  const { restore } = backup.data
  if (restore.state === 'done') return <Restored restore={restore} />
  if (isRestoring(restore)) {
    return (
      <Card>
        <CardContent>
          <RestoreProgress restore={restore} title={m.backup_restoring()} hint={m.backup_restoring_hint()} />
        </CardContent>
      </Card>
    )
  }
  return (
    <Choose
      token={token}
      backup={backup.data}
      looking={backup.isFetching}
      onLook={() => void backup.refetch()}
      lookFailed={backup.isError ? errorMessage(backup.error) : undefined}
    />
  )
}

function Folder({ children }: { children: ReactNode }) {
  return <code className="font-mono text-sm">{children}</code>
}

function Choose({
  token,
  backup: { snapshots, restore },
  looking,
  onLook,
  lookFailed,
}: {
  token: string
  backup: Backup
  looking: boolean
  onLook: () => void
  lookFailed: string | undefined
}) {
  const id = useId()
  const queryClient = useQueryClient()
  const readable = snapshots.filter((snapshot) => snapshot.contents)
  const [picked, setPicked] = useState<string>()
  // The newest holds the most, so it is the one unless another is picked.
  const chosen = readable.find((snapshot) => snapshot.name === picked) ?? readable[0]

  const start = useMutation({
    mutationFn: (withoutMissing: boolean) => {
      if (chosen === undefined) throw new Error('no snapshot to restore')
      return restoreBackup(token, { snapshot: chosen.name, withoutMissing })
    },
    onSuccess: (started) => queryClient.setQueryData(backupQuery(token).queryKey, { snapshots, restore: started }),
  })
  const incomplete = restore.state === 'failed' && restore.error === 'originals_incomplete'
  const missing = { count: restore.missing, shown: formatCount(restore.missing) }

  return (
    <Card>
      <CardContent>
        <ol className="flex flex-col gap-6">
          <Step number={1}>
            <p>{m.backup_step_copy()}</p>
            <ul className="flex list-disc flex-col gap-1 pl-5 text-sm text-muted-foreground">
              <li>
                <Folder>originals</Folder>: {m.backup_step_originals()}
              </li>
              <li>
                <Folder>snapshots</Folder>: {m.backup_step_snapshots()}
              </li>
              <li>
                <Folder>secret.key</Folder>: {m.backup_step_key()}
              </li>
            </ul>
            <p className="text-sm text-muted-foreground">{m.backup_step_owner()}</p>
          </Step>
          <Step number={2}>
            <p id={`${id}-choose`}>{m.backup_step_choose()}</p>
            {readable.length > 0 ? (
              <RadioGroup
                aria-labelledby={`${id}-choose`}
                value={chosen?.name}
                onValueChange={(value: unknown) => typeof value === 'string' && setPicked(value)}
              >
                {readable.map((snapshot) => (
                  <Field key={snapshot.name} orientation="horizontal">
                    <RadioGroupItem value={snapshot.name} id={`${id}-${snapshot.name}`} />
                    <FieldContent>
                      <FieldLabel htmlFor={`${id}-${snapshot.name}`}>{formatExactTime(snapshot.createdAt)}</FieldLabel>
                      <FieldDescription>{describeSnapshot(snapshot)}</FieldDescription>
                    </FieldContent>
                  </Field>
                ))}
              </RadioGroup>
            ) : (
              <p className="text-sm text-muted-foreground">
                {snapshots.length > 0 ? m.backup_none_readable() : m.backup_none()}
              </p>
            )}
            {lookFailed !== undefined && <p className="text-sm text-destructive">{lookFailed}</p>}
            <Button variant="outline" size="sm" className="self-start" disabled={looking} onClick={onLook}>
              {looking ? <Spinner data-icon="inline-start" /> : <RefreshCwIcon data-icon="inline-start" />}
              {m.backup_look_again()}
            </Button>
          </Step>
          <Step number={3}>
            <p>{m.backup_step_restore()}</p>
            {restore.state === 'failed' && (
              <Alert variant="destructive">
                <CircleAlertIcon />
                <AlertTitle>{m.restore_failed_title()}</AlertTitle>
                <AlertDescription className="flex flex-col items-start gap-3">
                  {incomplete ? m.backup_incomplete(missing) : codeMessage(restore.error ?? 'internal')}
                  {incomplete && (
                    <Button
                      variant="outline"
                      size="sm"
                      className="text-foreground"
                      disabled={chosen === undefined || start.isPending}
                      onClick={() => start.mutate(true)}
                    >
                      {m.backup_restore_anyway()}
                    </Button>
                  )}
                </AlertDescription>
              </Alert>
            )}
            {start.isError && (
              <Alert variant="destructive">
                <CircleAlertIcon />
                <AlertDescription>{errorMessage(start.error)}</AlertDescription>
              </Alert>
            )}
            <Button
              size="lg"
              className="self-start"
              disabled={chosen === undefined || start.isPending}
              onClick={() => start.mutate(false)}
            >
              {start.isPending && <Spinner data-icon="inline-start" />}
              {m.backup_restore()}
            </Button>
          </Step>
        </ol>
      </CardContent>
    </Card>
  )
}

function Restored({ restore }: { restore: Restore }) {
  const queryClient = useQueryClient()
  return (
    <Card>
      <CardContent className="flex flex-col gap-4">
        <Alert role="status">
          <CircleCheckIcon />
          <AlertTitle>{m.backup_done_title()}</AlertTitle>
          <AlertDescription>{m.backup_done()}</AlertDescription>
        </Alert>
        {restore.missing > 0 && (
          <Alert variant="destructive">
            <CircleAlertIcon />
            <AlertDescription>
              {m.backup_done_missing({ count: restore.missing, shown: formatCount(restore.missing) })}
            </AlertDescription>
          </Alert>
        )}
        {restore.secretsSealed && (
          <Alert>
            <CircleAlertIcon />
            <AlertDescription>{m.backup_done_sealed()}</AlertDescription>
          </Alert>
        )}
        <Link
          to="/sign-in"
          className={buttonVariants({ size: 'lg' })}
          // The server has accounts now; the next look at it must not see the old answer.
          onClick={() => queryClient.removeQueries({ queryKey: serverInfoQuery.queryKey })}
        >
          {m.invite_sign_in()}
        </Link>
      </CardContent>
    </Card>
  )
}
