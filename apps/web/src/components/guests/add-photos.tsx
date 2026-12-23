import {
  CircleAlertIcon,
  CircleCheckIcon,
  CirclePauseIcon,
  ClockIcon,
  ImageIcon,
  ImagePlusIcon,
  RotateCcwIcon,
  SendIcon,
  XIcon,
} from 'lucide-react'
import { type FormEvent, memo, useEffect, useId, useMemo, useRef, useState } from 'react'

import { TextField } from '@/components/text-field'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Progress } from '@/components/ui/progress'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Spinner } from '@/components/ui/spinner'
import { useWakeLock } from '@/hooks/use-wake-lock'
import { errorMessage } from '@/lib/api/errors'
import type { GuestAdding } from '@/lib/api/schema.gen'
import { formatBytes, formatCount } from '@/lib/format'
import { GUEST_FILES } from '@/lib/guests/files'
import {
  canRetry,
  type GuestFileStatus,
  type GuestItem,
  type GuestSender,
  type GuestSending,
  isUnderWay,
  summarize,
} from '@/lib/guests/sender'
import { m } from '@/paraglide/messages'

/** The server's limit for names, in characters. */
const NAME_MAX = 100
const NAME_KEY = 'elea.guest-name'

/** A browser may refuse to remember anything, as in a private window. */
function rememberedName(): string {
  try {
    return localStorage.getItem(NAME_KEY) ?? ''
  } catch {
    return ''
  }
}

function rememberName(name: string) {
  try {
    localStorage.setItem(NAME_KEY, name)
  } catch {
    // The guest types it again next time.
  }
}

/** What went wrong comes first, then what is on its way, and what arrived last. */
const ORDER: readonly GuestFileStatus[] = ['failed', 'sending', 'resuming', 'held', 'waiting', 'chosen', 'sent']

/** Where a guest without an account picks photos and videos, sends them, and sees them arrive. */
export function AddPhotos({
  sender,
  sending: { items, halted },
  adding,
}: {
  sender: GuestSender
  sending: GuestSending
  /** Absent once the link takes nothing any more. */
  adding: GuestAdding | null | undefined
}) {
  const id = useId()
  const input = useRef<HTMLInputElement>(null)
  const nameField = useRef<HTMLInputElement>(null)
  const [name, setName] = useState(rememberedName)
  const [nameError, setNameError] = useState<string>()
  const summary = useMemo(() => summarize(items), [items])
  const sorted = useMemo(() => ORDER.flatMap((status) => items.filter((item) => item.status === status)), [items])
  const stopped = halted !== undefined || !adding
  const busy = summary.underWay > 0
  useWakeLock(busy && !stopped)
  useStay(!stopped && (busy || summary.chosen > 0))
  useEffect(() => {
    const goOn = () => sender.resume()
    window.addEventListener('online', goOn)
    return () => window.removeEventListener('online', goOn)
  }, [sender])

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const trimmed = name.trim()
    if (trimmed === '' || [...trimmed].length > NAME_MAX) {
      setNameError(trimmed === '' ? m.guest_name_missing() : m.error_invalid_guest_name())
      nameField.current?.focus()
      return
    }
    setNameError(undefined)
    rememberName(trimmed)
    sender.start(trimmed)
  }

  const arrived = !busy && summary.sent > 0
  return (
    <Card role="region" aria-labelledby={`${id}-title`} className="w-full max-w-xl">
      <CardContent className="flex flex-col gap-5">
        <div className="flex flex-col gap-1.5">
          <h2 id={`${id}-title`} className="text-headline">
            {m.guest_add_title()}
          </h2>
          <p className="text-sm text-pretty text-muted-foreground">{m.guest_add_description()}</p>
        </div>
        {halted !== undefined || !adding ? (
          <Alert variant="destructive">
            <CircleAlertIcon />
            <AlertDescription>
              {halted ? errorMessage(halted) : m.error_adding_not_allowed()}
              {summary.sent > 0 &&
                ` ${m.guest_arrived_anyway({ count: summary.sent, shown: formatCount(summary.sent) })}`}
            </AlertDescription>
          </Alert>
        ) : (
          arrived && (
            <Alert role="status">
              <CircleCheckIcon className="text-primary" />
              <AlertTitle>{m.guest_arrived({ count: summary.sent, shown: formatCount(summary.sent) })}</AlertTitle>
              <AlertDescription>{m.guest_next({ days: adding.keptDays })}</AlertDescription>
            </Alert>
          )
        )}
        {busy && (
          <div className="flex flex-col gap-2">
            <p role="status" className="text-sm font-medium tabular-nums">
              {m.guest_progress({ sent: formatCount(summary.sent), total: formatCount(summary.total) })}
            </p>
            <Progress value={Math.round(summary.progress * 100)} aria-labelledby={`${id}-title`} />
            {!stopped && <p className="text-sm text-muted-foreground">{m.guest_stay()}</p>}
          </div>
        )}
        {sorted.length > 0 && (
          <ScrollArea className="-mx-2 [&>[data-slot=scroll-area-viewport]]:max-h-72">
            <ul aria-label={m.guest_files()} className="flex flex-col px-2">
              {sorted.map((item) => (
                <Row key={item.id} item={item} sender={sender} />
              ))}
            </ul>
          </ScrollArea>
        )}
        {adding && (
          <form noValidate onSubmit={submit} className="flex flex-col gap-5">
            {summary.chosen > 0 && (
              <TextField
                ref={nameField}
                label={m.guest_name_label()}
                description={m.guest_name_description()}
                autoComplete="name"
                disabled={busy}
                value={name}
                error={nameError}
                onChange={(event) => setName(event.target.value)}
              />
            )}
            <div className="flex flex-col gap-2 sm:flex-row-reverse sm:justify-end">
              {summary.chosen > 0 && (
                <Button type="submit" size="lg" disabled={stopped}>
                  <SendIcon data-icon="inline-start" />
                  {m.guest_send({ count: summary.chosen, shown: formatCount(summary.chosen) })}
                </Button>
              )}
              {halted ? (
                <Button size="lg" onClick={() => sender.resume()}>
                  <RotateCcwIcon data-icon="inline-start" />
                  {m.error_retry()}
                </Button>
              ) : (
                items.some(canRetry) && (
                  <Button size="lg" variant="secondary" onClick={() => sender.retry()}>
                    <RotateCcwIcon data-icon="inline-start" />
                    {m.guest_retry()}
                  </Button>
                )
              )}
              {!halted && (
                <Button
                  size="lg"
                  variant={items.length > 0 ? 'outline' : 'default'}
                  onClick={() => input.current?.click()}
                >
                  <ImagePlusIcon data-icon="inline-start" />
                  {items.length > 0 ? m.guest_choose_more() : m.guest_choose()}
                </Button>
              )}
            </div>
            <p className="text-xs text-pretty text-muted-foreground">{m.guest_metadata()}</p>
            <input
              ref={input}
              type="file"
              multiple
              accept={GUEST_FILES}
              hidden
              onChange={(event) => {
                sender.choose(event.currentTarget.files ?? [], adding.maxFileBytes)
                event.currentTarget.value = ''
              }}
            />
          </form>
        )}
      </CardContent>
    </Card>
  )
}

/** Asks before the page is left while files on it have not arrived. */
function useStay(active: boolean) {
  useEffect(() => {
    if (!active) return
    const ask = (event: BeforeUnloadEvent) => event.preventDefault()
    window.addEventListener('beforeunload', ask)
    return () => window.removeEventListener('beforeunload', ask)
  }, [active])
}

const ICONS = {
  chosen: <ImageIcon aria-hidden className="text-muted-foreground" />,
  waiting: <ClockIcon aria-hidden className="text-muted-foreground" />,
  sending: <Spinner aria-hidden className="text-muted-foreground" />,
  resuming: <Spinner aria-hidden className="text-muted-foreground" />,
  held: <CirclePauseIcon aria-hidden className="text-muted-foreground" />,
  sent: <CircleCheckIcon aria-hidden className="text-primary" />,
  failed: <CircleAlertIcon aria-hidden className="text-destructive" />,
} satisfies Record<GuestFileStatus, unknown>

function statusText({ status, sent, size, error }: GuestItem): string {
  switch (status) {
    case 'chosen':
      return formatBytes(size)
    case 'waiting':
      return m.upload_waiting()
    case 'sending':
      return m.upload_uploading({ sent: formatBytes(sent), size: formatBytes(size) })
    case 'resuming':
      return m.upload_resuming()
    case 'held':
      return m.guest_held()
    case 'sent':
      return m.guest_sent()
    case 'failed':
      return errorMessage(error)
  }
}

/** There may be hundreds, of which one or two change at a time. */
const Row = memo(function Row({ item, sender }: { item: GuestItem; sender: GuestSender }) {
  return (
    <li className="flex items-start gap-3 py-2 [&>svg]:mt-0.5 [&>svg]:size-4 [&>svg]:shrink-0">
      {ICONS[item.status]}
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <p className="truncate text-sm font-medium">{item.name}</p>
        <p className={item.status === 'failed' ? 'text-xs text-destructive' : 'text-xs text-muted-foreground'}>
          {statusText(item)}
        </p>
        {(item.status === 'sending' || item.status === 'resuming') && (
          <Progress value={Math.round((item.sent / item.size) * 100)} aria-label={item.name} />
        )}
      </div>
      {(item.status === 'chosen' || item.status === 'failed' || isUnderWay(item)) && (
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={m.guest_remove({ name: item.name })}
          onClick={() => sender.remove(item.id)}
        >
          <XIcon />
        </Button>
      )}
    </li>
  )
})
