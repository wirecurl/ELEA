import { useInfiniteQuery } from '@tanstack/react-query'
import { createFileRoute, useLocation, useNavigate, useRouter } from '@tanstack/react-router'
import { useEffect, useMemo } from 'react'

import { GuestViewer } from '@/components/guests/guest-viewer'
import { useGuestDecision } from '@/components/guests/use-guest-decision'
import { guestFilesQuery } from '@/lib/api/endpoints'
import { sentFiles } from '@/lib/guests/owner'

export const Route = createFileRoute('/_app/guest-photos/$fileId')({
  component: GuestFileViewer,
})

/** The viewer over what guests sent, which goes on to the next file after a decision. */
function GuestFileViewer() {
  const { fileId } = Route.useParams()
  const show = Route.useSearch({ select: (search) => search.show ?? 'waiting' })
  const navigate = useNavigate({ from: Route.fullPath })
  const router = useRouter()
  const fromGrid = useLocation({ select: (location) => location.state.fromTimeline === true })
  const list = useInfiniteQuery(guestFilesQuery(show))
  const files = useMemo(() => sentFiles(list.data), [list.data])
  const { entries, dialog } = useGuestDecision(show)
  const index = files.findIndex((file) => file.id === fileId)
  const file = files[index]

  const atEnd = index >= 0 && index === files.length - 1
  const { hasNextPage, isFetchingNextPage, fetchNextPage, isSuccess, isFetching } = list
  useEffect(() => {
    if (atEnd && hasNextPage && !isFetchingNextPage) void fetchNextPage()
  }, [atEnd, hasNextPage, isFetchingNextPage, fetchNextPage])

  const close = () => {
    if (fromGrid) router.history.back()
    else void navigate({ to: '/guest-photos', search: (search) => search, resetScroll: false })
  }
  // Decided about elsewhere, or an old address.
  const gone = isSuccess && !isFetching && file === undefined
  useEffect(() => {
    if (gone) void navigate({ to: '/guest-photos', search: (search) => search, replace: true, resetScroll: false })
  }, [gone, navigate])
  if (!file) return dialog

  const [previous, next] = [files[index - 1], files[index + 1]]
  const onShow = (id: string) =>
    navigate({
      params: { fileId: id },
      search: (search) => search,
      state: { fromTimeline: fromGrid },
      replace: true,
      resetScroll: false,
    })
  const leave = () => {
    const target = next ?? previous
    if (target) return onShow(target.id)
    return navigate({ to: '/guest-photos', search: (search) => search, replace: true, resetScroll: false })
  }
  return (
    <>
      <GuestViewer
        file={file}
        previous={previous}
        next={next}
        entries={entries([file], leave)}
        onShow={(id) => void onShow(id)}
        onClose={close}
      />
      {dialog}
    </>
  )
}
