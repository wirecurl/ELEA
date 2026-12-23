import { useInfiniteQuery } from '@tanstack/react-query'

import { LoadError } from '@/components/load-error'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Skeleton } from '@/components/ui/skeleton'
import { personFacesQuery } from '@/lib/api/endpoints'
import type { PersonSummary } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import { formatCount } from '@/lib/format'
import { personName } from '@/lib/people'
import { m } from '@/paraglide/messages'

import { Face } from './face'

/** Picks the face a person is shown by, the best looking first. */
export function CoverDialog({
  person,
  open,
  onOpenChange,
}: {
  person: PersonSummary
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  const command = useCommand()
  const faces = useInfiniteQuery({ ...personFacesQuery(person.id), enabled: open })
  const all = faces.data?.pages.flatMap((page) => page.faces) ?? []
  return (
    <Dialog open={open} onOpenChange={(next) => command.isPending || onOpenChange(next)}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>{m.person_cover_title()}</DialogTitle>
          <DialogDescription className="break-words">
            {m.person_cover_description({ name: personName(person) })}
          </DialogDescription>
        </DialogHeader>
        {faces.isError ? (
          <LoadError error={faces.error} onRetry={() => void faces.refetch()} />
        ) : (
          <div className="-m-2 flex max-h-[60svh] flex-col items-center gap-4 overflow-y-auto p-2">
            <ul className="grid w-full grid-cols-[repeat(auto-fill,minmax(--spacing(20),1fr))] gap-3">
              {faces.isPending
                ? [0, 1, 2, 3].map((index) => <Skeleton key={index} className="aspect-square rounded-full" />)
                : all.map((face, index) => (
                    <li key={face.id}>
                      <button
                        type="button"
                        aria-label={m.face_number({ number: formatCount(index + 1) })}
                        aria-pressed={face.id === person.coverFaceId}
                        disabled={command.isPending}
                        onClick={() =>
                          command.mutate(
                            { type: 'setPersonCover', personId: person.id, faceId: face.id },
                            { onSuccess: () => onOpenChange(false) },
                          )
                        }
                        className="block w-full rounded-full outline-none focus-visible:ring-3 focus-visible:ring-ring aria-pressed:ring-3 aria-pressed:ring-primary"
                      >
                        <Face id={face.id} className="w-full" />
                      </button>
                    </li>
                  ))}
            </ul>
            {faces.hasNextPage && (
              <Button variant="outline" disabled={faces.isFetchingNextPage} onClick={() => void faces.fetchNextPage()}>
                {m.ui_show_more()}
              </Button>
            )}
          </div>
        )}
      </DialogContent>
    </Dialog>
  )
}
