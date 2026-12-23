import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, Outlet } from '@tanstack/react-router'
import { CircleAlertIcon, ImagesIcon, PlayIcon } from 'lucide-react'
import { type FormEvent, type ReactNode, useCallback, useMemo, useState } from 'react'

import { AuthLayout } from '@/components/auth-layout'
import { AssetGrid } from '@/components/grid/asset-grid'
import { LoadError } from '@/components/load-error'
import { MediaUrlsContext } from '@/components/media-urls'
import { PagePlaceholder } from '@/components/page-placeholder'
import { useSlideshow } from '@/components/slideshow/use-slideshow'
import { TextField } from '@/components/text-field'
import { RevealContext, type RevealRequest } from '@/components/timeline/reveal'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { useDocumentTitle } from '@/hooks/use-document-title'
import { isApiError } from '@/lib/api/client'
import { linkAlbumQuery, linkAssetsQuery, linkMediaUrls, unlockLink } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { PublicAlbum, PublicAsset } from '@/lib/api/schema.gen'
import { publicTileOf } from '@/lib/assets'
import { formatCount } from '@/lib/format'
import { PRODUCT_NAME } from '@/lib/product'
import { m } from '@/paraglide/messages'

/** An album shown through a link to someone without an account; nothing here asks for a session. */
export const Route = createFileRoute('/s/$token')({
  component: LinkPage,
})

function LinkPage() {
  const { token } = Route.useParams()
  const album = useQuery(linkAlbumQuery(token))
  const assets = useInfiniteQuery({ ...linkAssetsQuery(token), enabled: album.isSuccess })
  const urls = useMemo(() => linkMediaUrls(token), [token])
  const [reveal, setReveal] = useState<RevealRequest>()

  const failure = album.error ?? assets.error
  if (isApiError(failure, 'link_password_required')) return <Unlock token={token} />
  if (isApiError(failure, 'link_not_found')) {
    return <AuthLayout title={m.link_page_gone_title()} description={errorMessage(failure)} />
  }
  if (album.isPending) {
    return (
      <div className="flex min-h-svh items-center justify-center">
        <Spinner aria-label={m.ui_loading()} className="size-6 text-muted-foreground" />
      </div>
    )
  }
  if (album.isError) {
    return (
      <AuthLayout title={m.error_title()}>
        <LoadError error={album.error} onRetry={() => void album.refetch()} />
      </AuthLayout>
    )
  }

  let content
  if (assets.isError) {
    content = <LoadError error={assets.error} onRetry={() => void assets.refetch()} />
  } else if (!assets.data) {
    content = <Skeleton role="status" aria-label={m.ui_loading()} className="h-48" />
  } else if (assets.data.pages[0]?.assets.length === 0) {
    content = <PagePlaceholder icon={ImagesIcon} title={m.album_empty_title()} description={m.link_page_empty()} />
  } else {
    content = (
      <LinkGrid
        token={token}
        assets={assets.data.pages.flatMap((page) => page.assets)}
        hasMore={assets.hasNextPage}
        loadingMore={assets.isFetchingNextPage}
        onMore={assets.fetchNextPage}
        reveal={reveal}
      />
    )
  }

  return (
    <MediaUrlsContext value={urls}>
      <RevealContext value={setReveal}>
        <Album token={token} album={album.data}>
          {content}
        </Album>
        <Outlet />
      </RevealContext>
    </MediaUrlsContext>
  )
}

function Album({ token, album, children }: { token: string; album: PublicAlbum; children: ReactNode }) {
  const slideshow = useSlideshow({ linkToken: token })
  useDocumentTitle(album.title)
  return (
    <div className="flex min-h-svh flex-col gap-6 px-4 pt-6 pb-12 md:px-6 md:pt-10">
      <header className="flex items-end justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1">
          <p className="text-sm font-semibold tracking-wide text-primary">{PRODUCT_NAME}</p>
          <h1 className="text-title text-balance md:text-display">{album.title}</h1>
          {typeof album.assetCount === 'number' && (
            <p className="text-sm text-muted-foreground">
              {m.timeline_count({ count: album.assetCount, shown: formatCount(album.assetCount) })}
            </p>
          )}
        </div>
        {typeof album.assetCount === 'number' && album.assetCount > 0 && (
          <Button variant="outline" onClick={() => slideshow.start()}>
            <PlayIcon data-icon="inline-start" />
            <span className="max-sm:sr-only">{m.slideshow()}</span>
          </Button>
        )}
        {slideshow.dialog}
      </header>
      <main className="flex flex-1 flex-col">{children}</main>
    </div>
  )
}

function LinkGrid({
  token,
  assets,
  hasMore,
  loadingMore,
  onMore,
  reveal,
}: {
  token: string
  assets: readonly PublicAsset[]
  hasMore: boolean
  loadingMore: boolean
  onMore: () => Promise<unknown>
  reveal?: RevealRequest
}) {
  const tiles = useMemo(() => assets.map(publicTileOf), [assets])
  const more = useCallback(() => {
    if (!loadingMore) void onMore()
  }, [loadingMore, onMore])
  return <AssetGrid assets={tiles} open={{ linkToken: token }} hasMore={hasMore} onMore={more} reveal={reveal} />
}

function Unlock({ token }: { token: string }) {
  const queryClient = useQueryClient()
  const [password, setPassword] = useState('')
  const [missing, setMissing] = useState(false)
  const unlock = useMutation({
    mutationFn: () => unlockLink(token, password),
    onSuccess: () => queryClient.resetQueries({ queryKey: linkAlbumQuery(token).queryKey }),
  })
  const wrong = isApiError(unlock.error, 'wrong_link_password')

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setMissing(password === '')
    if (password !== '') unlock.mutate()
  }

  return (
    <AuthLayout title={m.link_page_locked_title()} description={m.link_page_locked_description()}>
      <form noValidate onSubmit={submit} className="flex flex-col gap-6">
        {unlock.isError && !wrong && (
          <Alert variant="destructive">
            <CircleAlertIcon />
            <AlertDescription>{errorMessage(unlock.error)}</AlertDescription>
          </Alert>
        )}
        <TextField
          label={m.link_password()}
          type="password"
          autoComplete="current-password"
          autoFocus
          value={password}
          error={missing ? m.link_page_password_missing() : wrong ? errorMessage(unlock.error) : undefined}
          onChange={(event) => setPassword(event.target.value)}
        />
        <Button type="submit" size="lg" disabled={unlock.isPending}>
          {unlock.isPending && <Spinner data-icon="inline-start" />}
          {m.link_page_unlock()}
        </Button>
      </form>
    </AuthLayout>
  )
}
