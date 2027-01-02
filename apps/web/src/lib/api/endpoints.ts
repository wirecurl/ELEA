import { infiniteQueryOptions, queryOptions } from '@tanstack/react-query'

import { request, sendFile } from './client'
import type {
  AlbumLinkCreate,
  AlbumLinkUpdate,
  AlbumMemberUpdate,
  AlbumOrder,
  AlbumRule,
  AssetLabels,
  AssetMove,
  BackupRestoreRequest,
  ConfirmationPurpose,
  ContributionRules,
  CopyRequest,
  DeviceUse,
  DownloadRequest,
  Export,
  ExportCreate,
  FaceRecognitionUpdate,
  GuestFileFilter,
  HidingPreview,
  ImmichSourceCreate,
  ImmichSourceUpdate,
  ImportCreate,
  ImportFolderUpdate,
  ImportOptions,
  ImportRemark,
  ImportReport,
  InvitationAccept,
  InvitationCreate,
  JobQueueName,
  JobQueueUpdate,
  LeaveKeep,
  NavigationSettings,
  NoticeSettings,
  OidcConfirmationStart,
  OidcInvitationAccept,
  OidcProviderCreate,
  OidcProviderUpdate,
  OidcSignIn,
  PasskeyConfirmation,
  PasskeyCreate,
  PasskeySignIn,
  PasswordChange,
  PhotoEdit,
  PresetCreate,
  PresetMove,
  PresetRename,
  SessionCreate,
  SettingsUpdate,
  SmartSearchUpdate,
  SubjectSelectionUpdate,
  TextRecognitionUpdate,
  TimelineScope,
  UserUpdate,
} from './schema.gen'
import type { SingleKind } from '@/lib/masks'
import type { MemoryOf } from '@/lib/memories'
import { isUnfinished } from '@/lib/recognition'
import { isRestoring } from '@/lib/snapshots'
import { type SearchOf, searchBody } from '@/lib/search'
import { type MonthPart, PART_SIZE } from '@/lib/timeline/parts'
import type { TimelineOf } from '@/lib/timeline/views'

/** How often to ask how far a restore is. */
const RESTORE_POLL_MS = 1_000
/** How often to ask how far looking at the photos is. */
const PROGRESS_INTERVAL = 30_000

export const serverInfoQuery = queryOptions({
  queryKey: ['server'],
  queryFn: ({ signal }) => request('get', '/api/server', { signal }),
})

export const meQuery = queryOptions({
  queryKey: ['me'],
  queryFn: ({ signal }) => request('get', '/api/me', { signal }),
})

export const invitationQuery = (token: string) =>
  queryOptions({
    queryKey: ['invitations', token],
    queryFn: ({ signal }) => request('get', '/api/invitations/{token}', { params: { token }, signal }),
    // Checked once; a refetch must not swap a half-filled form for an error. Accepting reports any change.
    staleTime: Infinity,
  })

export const signIn = (body: SessionCreate) => request('post', '/api/auth/session', { body })

export const signOut = () => request('delete', '/api/auth/session')

/** What a server without accounts can be restored from, and how far that is. */
export const backupQuery = (token: string) =>
  queryOptions({
    queryKey: ['backup', token],
    queryFn: ({ signal }) => request('get', '/api/invitations/{token}/backup', { params: { token }, signal }),
    refetchInterval: ({ state }) => (isRestoring(state.data?.restore) ? RESTORE_POLL_MS : false),
  })

export const restoreBackup = (token: string, body: BackupRestoreRequest) =>
  request('post', '/api/invitations/{token}/backup', { params: { token }, body })

/** Creates the account and signs it in; answers with the new user. */
export const acceptInvitation = (token: string, body: InvitationAccept) =>
  request('post', '/api/invitations/{token}/accept', { params: { token }, body })

/** The providers people may sign in with; none when the server has no public address. */
export const oidcSignInProvidersQuery = queryOptions({
  queryKey: ['oidc-providers'],
  queryFn: ({ signal }) => request('get', '/api/auth/oidc/providers', { signal }),
})

/** Answers with the provider's address to send the browser to; it comes back to the server, then to `redirect`. */
export const startOidcSignIn = (id: string, body: OidcSignIn) =>
  request('post', '/api/auth/oidc/providers/{id}/sign-in', { params: { id }, body })

/** Like `startOidcSignIn`; the account is created when the browser comes back from the provider. */
export const startOidcInvitation = (token: string, body: OidcInvitationAccept) =>
  request('post', '/api/invitations/{token}/oidc', { params: { token }, body })

export const signInMethodsQuery = queryOptions({
  queryKey: ['sign-in-methods'],
  queryFn: ({ signal }) => request('get', '/api/me/sign-in-methods', { signal }),
})

/** Answers with the provider's address; the identity is linked when the browser comes back. */
export const startOidcLink = (id: string) => request('post', '/api/me/oidc-identities/{id}', { params: { id } })

/**
 * Signing in again at a provider the account is linked to, which confirms this session for a few minutes. The browser
 * comes back to `body.redirect`, or to the account page without one.
 */
export const startOidcConfirmation = (id: string, body: OidcConfirmationStart) =>
  request('post', '/api/me/oidc-identities/{id}/confirmation', { params: { id }, body })

/** Refused when it is the account's last way to sign in. */
export const unlinkOidcIdentity = (id: string) => request('delete', '/api/me/oidc-identities/{id}', { params: { id } })

/** An app waiting to be signed in through this browser. */
export const appSignInQuery = (id: string) =>
  queryOptions({
    queryKey: ['app-sign-ins', id],
    queryFn: ({ signal }) => request('get', '/api/auth/app-sign-ins/{id}', { params: { id }, signal }),
    // Answering ends the request, so a refetch would turn the page into an error on its way back to the app.
    staleTime: Infinity,
  })

/** Answers with the app's address and a code for it; the browser goes there next. */
export const approveAppSignIn = (id: string) =>
  request('post', '/api/auth/app-sign-ins/{id}/approval', { params: { id } })

/** Answers with the app's address, telling it the sign-in was cancelled. */
export const cancelAppSignIn = (id: string) => request('delete', '/api/auth/app-sign-ins/{id}', { params: { id } })

export const devicesQuery = queryOptions({
  queryKey: ['devices'],
  queryFn: ({ signal }) => request('get', '/api/devices', { signal }),
})

export const revokeDevice = (id: string) => request('delete', '/api/devices/{id}', { params: { id } })

export const setDeviceUse = (id: string, use: DeviceUse) =>
  request('put', '/api/devices/{id}/use', { params: { id }, body: use })

export const deletedFilesQuery = queryOptions({
  queryKey: ['deleted-files'],
  queryFn: ({ signal }) => request('get', '/api/me/deleted-files', { signal }),
})

/** Lets devices back up again what the user deleted for good. */
export const forgetDeletedFiles = () => request('delete', '/api/me/deleted-files')

/** Signs out the user's other web sessions; devices stay signed in. */
export const changePassword = (body: PasswordChange) => request('post', '/api/me/password', { body })

export const passkeysQuery = queryOptions({
  queryKey: ['passkeys'],
  queryFn: ({ signal }) => request('get', '/api/me/passkeys', { signal }),
})

/** Lets this session do for a few minutes what `purpose` says, such as start registering passkeys for the account. */
export const confirmPassword = (password: string, purpose: ConfirmationPurpose) =>
  request('post', '/api/me/confirmation', { body: { password, purpose } })

/** Asks for one of the user's own passkeys, to confirm this session like the password does. */
export const startPasskeyConfirmation = () => request('post', '/api/me/confirmation/passkey/challenge')

export const confirmWithPasskey = (body: PasskeyConfirmation) =>
  request('post', '/api/me/confirmation/passkey', { body })

export const startPasskeyRegistration = () => request('post', '/api/me/passkeys/registration')

export const registerPasskey = (body: PasskeyCreate) => request('post', '/api/me/passkeys', { body })

export const renamePasskey = (id: string, name: string) =>
  request('patch', '/api/me/passkeys/{id}', { params: { id }, body: { name } })

export const deletePasskey = (id: string) => request('delete', '/api/me/passkeys/{id}', { params: { id } })

export const startPasskeySignIn = (signal?: AbortSignal) => request('post', '/api/auth/passkey/challenge', { signal })

export const signInWithPasskey = (body: PasskeySignIn) => request('post', '/api/auth/passkey', { body })

export const settingsQuery = queryOptions({
  queryKey: ['admin', 'settings'],
  queryFn: ({ signal }) => request('get', '/api/admin/settings', { signal }),
})

export const updateSettings = (body: SettingsUpdate) => request('patch', '/api/admin/settings', { body })

export const smartSearchQuery = queryOptions({
  queryKey: ['admin', 'smart-search'],
  queryFn: ({ signal }) => request('get', '/api/admin/smart-search', { signal }),
})

/** Turning it on fetches the model when it is not there yet. */
export const updateSmartSearch = (body: SmartSearchUpdate) => request('patch', '/api/admin/smart-search', { body })

/** Fetches the model again, such as after a failed download. */
export const downloadSearchModel = () => request('post', '/api/admin/smart-search/download')

export const facesQuery = queryOptions({
  queryKey: ['admin', 'faces'],
  queryFn: ({ signal }) => request('get', '/api/admin/faces', { signal }),
})

/** Turning it on needs the licence of the models accepted, and fetches them when they are not there yet. */
export const updateFaces = (body: FaceRecognitionUpdate) => request('patch', '/api/admin/faces', { body })

/** Fetches the models again, such as after a failed download. */
export const downloadFaceModels = () => request('post', '/api/admin/faces/download')

/** Turns the search for faces off and deletes what it found in every library; what users said about people stays. */
export const deleteFaces = () => request('delete', '/api/admin/faces')

export const textRecognitionQuery = queryOptions({
  queryKey: ['admin', 'text-recognition'],
  queryFn: ({ signal }) => request('get', '/api/admin/text-recognition', { signal }),
})

/** Turning it on fetches the models when they are not there yet. */
export const updateTextRecognition = (body: TextRecognitionUpdate) =>
  request('patch', '/api/admin/text-recognition', { body })

/** Fetches the models again, such as after a failed download. */
export const downloadTextModels = () => request('post', '/api/admin/text-recognition/download')

/** Turns the recognition off and deletes the text it read in every library. */
export const deleteTexts = () => request('delete', '/api/admin/text-recognition')

export const subjectSelectionQuery = queryOptions({
  queryKey: ['admin', 'subjects'],
  queryFn: ({ signal }) => request('get', '/api/admin/subjects', { signal }),
})

/** Turning it on fetches the models that are not there yet. */
export const updateSubjectSelection = (body: SubjectSelectionUpdate) =>
  request('patch', '/api/admin/subjects', { body })

/** Fetches the models that are missing, such as after a failed download. */
export const downloadSubjectModels = () => request('post', '/api/admin/subjects/download')

export const snapshotsQuery = queryOptions({
  queryKey: ['admin', 'snapshots'],
  queryFn: ({ signal }) => request('get', '/api/admin/snapshots', { signal }),
})

/** What going back to the snapshot would change, which the server works out anew each time. */
export const snapshotChangesQuery = (name: string) =>
  queryOptions({
    queryKey: ['admin', 'snapshots', name, 'changes'],
    queryFn: ({ signal }) => request('get', '/api/admin/snapshots/{name}/changes', { params: { name }, signal }),
  })

/** Starts going back; `albumName` is the album each person finds their photos in that arrived since. */
export const goBack = (name: string, albumName: string) =>
  request('post', '/api/admin/snapshots/{name}/restore', { params: { name }, body: { albumName } })

/** Going back to a snapshot: how far it is, or how the last one ended. */
export const restoreQuery = queryOptions({
  queryKey: ['admin', 'restore'],
  queryFn: ({ signal }) => request('get', '/api/admin/restore', { signal }),
  refetchInterval: ({ state }) => (isRestoring(state.data) ? RESTORE_POLL_MS : false),
})

/** Answers once the snapshot is written, which takes a while for a large library. */
export const createSnapshot = () => request('post', '/api/admin/snapshots')

export const storageQuery = queryOptions({
  queryKey: ['admin', 'storage'],
  queryFn: ({ signal }) => request('get', '/api/admin/storage', { signal }),
})

export const integrityQuery = queryOptions({
  queryKey: ['admin', 'integrity'],
  queryFn: ({ signal }) => request('get', '/api/admin/integrity', { signal }),
})

export const jobQueuesQuery = queryOptions({
  queryKey: ['admin', 'jobs'],
  queryFn: ({ signal }) => request('get', '/api/admin/jobs', { signal }),
})

/** Every change of a queue answers with all of them. */
export const updateJobQueue = (queue: JobQueueName, body: JobQueueUpdate) =>
  request('patch', '/api/admin/jobs/{queue}', { params: { queue }, body })

/** Has the queue look for what there is to do now. */
export const runJobQueue = (queue: JobQueueName) =>
  request('post', '/api/admin/jobs/{queue}/run', { params: { queue } })

/** Queues the jobs that ran out of attempts again. */
export const retryJobQueue = (queue: JobQueueName) =>
  request('post', '/api/admin/jobs/{queue}/retry', { params: { queue } })

export const immichSourcesQuery = queryOptions({
  queryKey: ['admin', 'immich-sources'],
  queryFn: ({ signal }) => request('get', '/api/admin/immich-sources', { signal }),
})

/** The server checks address and key against Immich before it saves them. */
export const createImmichSource = (body: ImmichSourceCreate) => request('post', '/api/admin/immich-sources', { body })

export const updateImmichSource = (id: string, body: ImmichSourceUpdate) =>
  request('patch', '/api/admin/immich-sources/{id}', { params: { id }, body })

/** What the source imported stays. */
export const deleteImmichSource = (id: string) =>
  request('delete', '/api/admin/immich-sources/{id}', { params: { id } })

/** Queues a run unless one is queued or running; answers with the source. */
export const runImmichSource = (id: string) => request('post', '/api/admin/immich-sources/{id}/run', { params: { id } })

/** Takes a queued run out and asks a running one to stop after the asset it is on; answers with the source. */
export const stopImmichSource = (id: string) =>
  request('post', '/api/admin/immich-sources/{id}/stop', { params: { id } })

export const oidcProvidersQuery = queryOptions({
  queryKey: ['admin', 'oidc-providers'],
  queryFn: ({ signal }) => request('get', '/api/admin/oidc-providers', { signal }),
})

/** The server reads the provider's discovery document before it saves it. */
export const createOidcProvider = (body: OidcProviderCreate) => request('post', '/api/admin/oidc-providers', { body })

export const updateOidcProvider = (id: string, body: OidcProviderUpdate) =>
  request('patch', '/api/admin/oidc-providers/{id}', { params: { id }, body })

/** Refused while it is the only way someone signs in. */
export const deleteOidcProvider = (id: string) =>
  request('delete', '/api/admin/oidc-providers/{id}', { params: { id } })

export const usersQuery = queryOptions({
  queryKey: ['admin', 'users'],
  queryFn: ({ signal }) => request('get', '/api/admin/users', { signal }),
})

/** Disabling an account also signs out its sessions and devices. */
export const updateUser = (id: string, body: UserUpdate) =>
  request('patch', '/api/admin/users/{id}', { params: { id }, body })

export const invitationsQuery = queryOptions({
  queryKey: ['admin', 'invitations'],
  queryFn: ({ signal }) => request('get', '/api/admin/invitations', { signal }),
})

/** Answers with the link, which the server shows only this once. */
export const createInvitation = (body: InvitationCreate) => request('post', '/api/admin/invitations', { body })

export const withdrawInvitation = (id: string) => request('delete', '/api/admin/invitations/{id}', { params: { id } })

/** Whether an export shows that it holds hidden photos, which the server does while their area is open. */
export const isUnlocked = ({ includesHidden, state }: Export) => includesHidden && state !== 'locked'

/** The exports the user prepared. Asked again while one is being prepared, or a part may be on its way. */
export const exportsQuery = queryOptions({
  queryKey: ['exports'],
  queryFn: ({ signal }) => request('get', '/api/exports', { signal }),
  refetchInterval: ({ state: { data } }) => {
    if (data?.some(({ state }) => state === 'preparing')) return 2_000
    // What holds hidden photos locks again some time after it was unlocked.
    const changes = (item: Export) => isUnlocked(item) || item.parts.some(({ downloaded }) => !downloaded)
    return data?.some(changes) ? 10_000 : false
  },
})

export const createExport = (body: ExportCreate) => request('post', '/api/exports', { body })

export const deleteExport = (id: string) => request('delete', '/api/exports/{id}', { params: { id } })

/** The ZIP archive of a part, for the browser to download. */
export const exportPartUrl = (id: string, number: number) => `/api/exports/${id}/parts/${number}`

export const librariesQuery = queryOptions({
  queryKey: ['libraries'],
  queryFn: ({ signal }) => request('get', '/api/libraries', { signal }),
})

/** Every enabled user by name, to choose whom to invite into the shared library. */
export const userNamesQuery = queryOptions({
  queryKey: ['users'],
  queryFn: ({ signal }) => request('get', '/api/users', { signal }),
})

/** Invitations the user received and, for members, those pending for the shared library. */
export const libraryInvitationsQuery = queryOptions({
  queryKey: ['libraries', 'invitations'],
  queryFn: ({ signal }) => request('get', '/api/libraries/shared/invitations', { signal }),
})

export const contributionRulesQuery = queryOptions({
  queryKey: ['libraries', 'rules'],
  queryFn: ({ signal }) => request('get', '/api/me/contribution-rules', { signal }),
})

export const createSharedLibrary = (name: string) => request('post', '/api/libraries/shared', { body: { name } })

export const renameSharedLibrary = (name: string) => request('patch', '/api/libraries/shared', { body: { name } })

export const inviteToSharedLibrary = (userId: string) =>
  request('post', '/api/libraries/shared/invitations', { body: { userId } })

export const acceptLibraryInvitation = (id: string) =>
  request('post', '/api/libraries/shared/invitations/{id}/accept', { params: { id } })

export const declineLibraryInvitation = (id: string) =>
  request('post', '/api/libraries/shared/invitations/{id}/decline', { params: { id } })

/** The last member to leave takes every asset along, and the shared library is gone. */
export const leaveSharedLibrary = (keep: LeaveKeep) =>
  request('post', '/api/libraries/shared/leave', { body: { keep } })

export const replaceContributionRules = (body: ContributionRules) =>
  request('put', '/api/me/contribution-rules', { body })

/** The start of the query keys of a timeline. */
export const timelineKey = ({ view, scope, place, person, order, collection, trip }: TimelineOf) =>
  ['timeline', view, scope, place ?? null, person ?? null, order ?? null, collection ?? null, trip ?? null] as const

/** The library view is the server's default and goes unnamed. */
const timelineParams = ({ view, scope, place, person, collection, trip }: TimelineOf) => ({
  scope,
  view: view === 'library' ? undefined : view,
  place,
  person,
  collection,
  trip,
})

export const timelineBucketsQuery = (timeline: TimelineOf) =>
  queryOptions({
    queryKey: [...timelineKey(timeline), 'buckets'],
    queryFn: ({ signal }) =>
      request('get', '/api/timeline/buckets', {
        query: { ...timelineParams(timeline), order: timeline.order },
        signal,
      }),
  })

/** The assets of a part of a month, newest first. */
export const timelinePartQuery = (timeline: TimelineOf, { month, index }: Omit<MonthPart, 'key'>) =>
  queryOptions({
    queryKey: [...timelineKey(timeline), 'month', month, index],
    queryFn: ({ signal }) =>
      request('get', '/api/timeline', {
        query: {
          ...timelineParams(timeline),
          order: timeline.order,
          month,
          offset: index * PART_SIZE,
          limit: PART_SIZE,
        },
        signal,
      }),
  })

/** Where a timeline shows an asset, or the one its stack is shown as. */
export const timelinePositionQuery = (timeline: TimelineOf, id: string) =>
  queryOptions({
    queryKey: [...timelineKey(timeline), 'position', id],
    queryFn: ({ signal }) =>
      request('get', '/api/timeline/positions/{id}', {
        params: { id },
        query: { ...timelineParams(timeline), order: timeline.order },
        signal,
      }),
  })

/** The assets of a stack that the timeline shows, earliest first, and its key photo. */
export const timelineStackQuery = (timeline: TimelineOf, id: string) =>
  queryOptions({
    queryKey: [...timelineKey(timeline), 'stack', id],
    queryFn: ({ signal }) =>
      request('get', '/api/timeline/stacks/{id}', { params: { id }, query: timelineParams(timeline), signal }),
  })

/** A photo with those of the same subject taken around it, earliest first. */
export const nearbyPhotosQuery = (id: string) =>
  queryOptions({
    queryKey: ['assets', id, 'nearby'],
    queryFn: ({ signal }) => request('get', '/api/assets/{id}/nearby', { params: { id }, signal }),
  })

/** Places by the start of their name, from the server's offline dataset, the best match first. */
export const placeSearchQuery = (name: string) =>
  queryOptions({
    queryKey: ['place-search', name],
    queryFn: ({ signal }) => request('get', '/api/places/search', { query: { name }, signal }),
    // The dataset only changes with the server.
    staleTime: Infinity,
  })

/** The places of the assets the library timeline of the scope shows, the one with the most first. */
export const placesQuery = (scope: TimelineScope) =>
  queryOptions({
    queryKey: ['timeline', 'places', scope],
    queryFn: ({ signal }) => request('get', '/api/places', { query: { scope }, signal }),
  })

/** The collections that hold something in the library view of the scope. */
export const collectionsQuery = (scope: TimelineScope) =>
  queryOptions({
    queryKey: ['timeline', 'collections', scope],
    queryFn: ({ signal }) => request('get', '/api/collections', { query: { scope }, signal }),
  })

/** The user's trips with something in the library view of the scope, hidden ones too, the latest first. */
export const tripsQuery = (scope: TimelineScope) =>
  queryOptions({
    queryKey: ['timeline', 'trips', scope],
    queryFn: ({ signal }) => request('get', '/api/trips', { query: { scope }, signal }),
  })

/** What the user pinned to the top of their collections. */
export const pinsQuery = queryOptions({
  queryKey: ['pins'],
  queryFn: ({ signal }) => request('get', '/api/pins', { signal }),
})

/** How far recognising what the photos of the collections show is, asked for again while it goes on. */
export const collectionProgressQuery = (scope: TimelineScope) =>
  queryOptions({
    queryKey: ['collection-progress', scope],
    queryFn: ({ signal }) => request('get', '/api/collections/progress', { query: { scope }, signal }),
    refetchInterval: ({ state: { data } }) =>
      data && [data.contents, data.qrCodes].some(isUnfinished) ? PROGRESS_INTERVAL : false,
  })

/** The people of the scope's libraries, those with a name first, hidden ones included. */
export const peopleQuery = (scope: TimelineScope) =>
  queryOptions({
    queryKey: ['people', 'list', scope],
    queryFn: ({ signal }) => request('get', '/api/people', { query: { scope }, signal }),
  })

export const personQuery = (id: string) =>
  queryOptions({
    queryKey: ['people', 'one', id],
    queryFn: ({ signal }) => request('get', '/api/people/{id}', { params: { id }, signal }),
  })

/** What the server is not sure about and asks the user. */
export const peopleSuggestionsQuery = (scope: TimelineScope) =>
  queryOptions({
    queryKey: ['people', 'suggestions', scope],
    queryFn: ({ signal }) => request('get', '/api/people/suggestions', { query: { scope }, signal }),
  })

const FACES_PAGE_SIZE = 60

/** A person's faces, the best looking first. */
export const personFacesQuery = (id: string) =>
  infiniteQueryOptions({
    queryKey: ['people', 'faces', id],
    queryFn: ({ pageParam, signal }) =>
      request('get', '/api/people/{id}/faces', {
        params: { id },
        query: { offset: pageParam, limit: FACES_PAGE_SIZE },
        signal,
      }),
    initialPageParam: 0,
    getNextPageParam: (last: { hasMore: boolean }, pages: readonly unknown[]) =>
      last.hasMore ? pages.length * FACES_PAGE_SIZE : undefined,
  })

/** A face cut out of its photo, as a small square JPEG; a page that shows it asks again once `version` is another. */
export const faceUrl = (id: string, version?: string) =>
  `/api/faces/${encodeURIComponent(id)}/thumbnail${version === undefined ? '' : `?v=${encodeURIComponent(version)}`}`

export const assetQuery = (id: string) =>
  queryOptions({
    queryKey: ['assets', id],
    queryFn: ({ signal }) => request('get', '/api/assets/{id}', { params: { id }, signal }),
  })

/**
 * The text in a photo, as it is placed in the `picture` that shows: another turn or crop has another one. The words
 * that `find` looks for are marked. `original` is for the photo without its edit.
 */
export const assetTextQuery = (id: string, of: { find?: string; original: boolean; picture?: string }) =>
  queryOptions({
    queryKey: ['assets', id, 'text', of],
    queryFn: ({ signal }) =>
      request('get', '/api/assets/{id}/text', {
        params: { id },
        query: { find: of.find, original: of.original },
        signal,
      }),
  })

/** The QR codes in a photo; where they are depends on `original` and `picture` as with its text. */
export const assetCodesQuery = (id: string, of: { original: boolean; picture?: string }) =>
  queryOptions({
    queryKey: ['assets', id, 'codes', of],
    queryFn: ({ signal }) =>
      request('get', '/api/assets/{id}/codes', { params: { id }, query: { original: of.original }, signal }),
  })

const assetPath = (id: string) => `/api/assets/${encodeURIComponent(id)}`

/**
 * The address of a picture that may change, as with an edit. An image keeps what it shows for as long as its address
 * is the same, so the version, the asset's thumbhash, is new with every picture; the server does not read it.
 */
const versioned = (path: string, version: string | null | undefined) =>
  version ? `${path}?v=${encodeURIComponent(version)}` : path

/** A JPEG that fits 512 px; answers 404 while it is being made. */
export const thumbnailUrl = (id: string, version?: string | null) => versioned(`${assetPath(id)}/thumbnail`, version)

/** A JPEG that fits 2048 px; answers 404 while it is being made. */
export const previewUrl = (id: string, version?: string | null) => versioned(`${assetPath(id)}/preview`, version)

/** The thumbnail and preview of the photo without its edit; what they show changes with the file the asset shows. */
export const uneditedThumbnailUrl = (id: string) => `${assetPath(id)}/thumbnail?unedited=true`
export const uneditedPreviewUrl = (id: string, version?: string) =>
  `${assetPath(id)}/preview?unedited=true${version ? `&v=${encodeURIComponent(version)}` : ''}`

/** The preview without the edit in Display P3; answers 204 for a photo in sRGB, and 404 on a server that makes none. */
export const uneditedWidePreviewUrl = (id: string, version: string) =>
  `${assetPath(id)}/unedited/preview?v=${encodeURIComponent(version)}`

/** The light of the RAW behind the photo, as large as its preview without the edit; there once `/sensor-light` says so. */
export const sensorLightUrl = (id: string, version: string) =>
  `${assetPath(id)}/sensor-light/picture?v=${encodeURIComponent(version)}`

/**
 * Has the server find the subject of a photo or its sky, which may take a minute. Once it has begun, it goes on when nobody
 * waits any more; before that it is dropped.
 */
export const findSubjectMap = (id: string, kind: SingleKind, signal: AbortSignal) =>
  request('post', '/api/assets/{id}/subject', {
    params: { id },
    // A server that finds no sky knows no kinds.
    query: { kind: kind === 'subject' ? undefined : kind },
    signal,
  })

/** Has the server tell the persons of a photo apart, in the same way. */
export const findPersons = (id: string, signal: AbortSignal) =>
  request('post', '/api/assets/{id}/persons', { params: { id }, signal })

/** The map of a subject of the photo, which its name tells from any other. */
export const subjectUrl = (id: string, map: string) => `${assetPath(id)}/subject/${encodeURIComponent(map)}`

/** The photo without its edit as a JPEG in full size, for a browser that cannot read its file; made when first asked for. */
export const uneditedUrl = (id: string, version: string) => `${assetPath(id)}/unedited?v=${encodeURIComponent(version)}`

export const originalUrl = (id: string, resourceId: string) =>
  `${assetPath(id)}/resources/${encodeURIComponent(resourceId)}/original`

/** The preview of a photo among an asset's files that the asset does not show; made when first asked for. */
export const resourcePreviewUrl = (id: string, resourceId: string) =>
  `${assetPath(id)}/resources/${encodeURIComponent(resourceId)}/preview`

/** `light` starts at once everywhere; without it comes the original, if the browser decodes it. */
export type VideoQuality = 'light'

/**
 * How much of a video: what shows of it, whose address changes with `version`, the asset's thumbhash; the part made
 * under the id `trim`; or all of it.
 */
export type VideoExtent = { version?: string | null } | { trim: string } | { whole: true }

const videoOf = (path: string, codecs: readonly string[], extent: VideoExtent, quality?: VideoQuality) => {
  const of =
    'trim' in extent
      ? `&trim=${encodeURIComponent(extent.trim)}`
      : 'whole' in extent
        ? '&whole=true'
        : extent.version
          ? `&v=${encodeURIComponent(extent.version)}`
          : ''
  return `${path}/video?codecs=${codecs.join(',')}${of}${quality ? `&quality=${quality}` : ''}`
}

/**
 * The video an asset plays, or the motion video of a Live Photo, for a browser that decodes `codecs`. Answers 202 while
 * the light version is made, unless the original will do.
 */
export const videoUrl = (id: string, codecs: readonly string[], extent: VideoExtent, quality?: VideoQuality) =>
  videoOf(assetPath(id), codecs, extent, quality)

/** The part a trimmed video shows, as a download; `not_ready` while the server makes it. */
export const trimmedUrl = (id: string) => `${assetPath(id)}/trimmed`

/** Groups are read a page at a time, as each card of the list shows its assets. */
const DUPLICATES_PAGE_SIZE = 50

/** The open groups of suggested duplicates, newest first; resolving them lets later ones move up. */
export const duplicatesQuery = infiniteQueryOptions({
  queryKey: ['duplicates'],
  queryFn: ({ pageParam, signal }) =>
    request('get', '/api/duplicates', { query: { offset: pageParam, limit: DUPLICATES_PAGE_SIZE }, signal }),
  initialPageParam: 0,
  getNextPageParam: (last, pages) =>
    last.hasMore ? pages.reduce((count, page) => count + page.groups.length, 0) : undefined,
})

/** Its assets are not suggested together again, for everyone who sees the group. */
export const dismissDuplicates = (id: string) => request('post', '/api/duplicates/{id}/dismiss', { params: { id } })

/** The most assets one download holds. */
export const MAX_DOWNLOAD = 1000

/**
 * Checks the assets and keeps them for 10 minutes for {@link downloadUrl}. Answers nothing while the server still makes
 * the parts of trimmed videos.
 */
export const createDownload = (body: DownloadRequest, signal: AbortSignal) =>
  request('post', '/api/downloads', { body, signal })

/** A ZIP archive of the originals the download's assets show. */
export const downloadUrl = (id: string) => `/api/downloads/${encodeURIComponent(id)}`

/** The most assets one order of copies holds. */
export const MAX_COPIES = 500

/** Has copies to pass on made. The server gives them up when nobody asks {@link copiesProgress} for 2 minutes. */
export const createCopies = (body: CopyRequest) => request('post', '/api/copies', { body })

export const copiesProgress = (id: string, signal: AbortSignal) =>
  request('get', '/api/copies/{id}', { params: { id }, signal })

export const deleteCopies = (id: string) => request('delete', '/api/copies/{id}', { params: { id } })

const copiesPath = (id: string) => `/api/copies/${encodeURIComponent(id)}`

/** A ZIP archive of all the copies, once they are made. */
export const copiesUrl = (id: string) => `${copiesPath(id)}/archive`

/** What one of them is of: an asset, or one of its versions by the place it was ordered in. */
export interface CopiedItem {
  assetId: string
  version?: number
}

/** One of them. */
export const copyUrl = (id: string, { assetId, version }: CopiedItem) =>
  `${copiesPath(id)}/files/${encodeURIComponent(assetId)}${version === undefined ? '' : `?version=${version}`}`

/** Assets already in the target stay as they are; the move happens for all of them or none. */
export const moveAssets = (body: AssetMove) => request('post', '/api/assets/move', { body })

export const albumsQuery = queryOptions({
  queryKey: ['albums'],
  queryFn: ({ signal }) => request('get', '/api/albums', { signal }),
})

/** The same albums without waiting for the smart ones the server has yet to count. */
export const knownAlbumsQuery = queryOptions({
  queryKey: [...albumsQuery.queryKey, 'known'],
  queryFn: ({ signal }) => request('get', '/api/albums', { query: { counted: 'known' }, signal }),
})

/** The links that show an album to people without an account, newest first; only its owner sees them. */
export const albumLinksQuery = (id: string) =>
  queryOptions({
    queryKey: ['albums', id, 'links'],
    queryFn: ({ signal }) => request('get', '/api/albums/{id}/links', { params: { id }, signal }),
  })

/** Answers with the link's token, the only time it is shown. */
export const createAlbumLink = (id: string, body: AlbumLinkCreate) =>
  request('post', '/api/albums/{id}/links', { params: { id }, body })

export const updateAlbumLink = (id: string, linkId: string, body: AlbumLinkUpdate) =>
  request('patch', '/api/albums/{id}/links/{linkId}', { params: { id, linkId }, body })

export const revokeAlbumLink = (id: string, linkId: string) =>
  request('delete', '/api/albums/{id}/links/{linkId}', { params: { id, linkId } })

/** How many assets a page of a list holds. */
export const PAGE_SIZE = 200

const nextOffset = (last: { hasMore: boolean }, pages: readonly unknown[]) =>
  last.hasMore ? pages.length * PAGE_SIZE : undefined

/** Whom an album is shared with, and what they may do with it. */
export const albumSharingQuery = (id: string) =>
  queryOptions({
    queryKey: ['albums', id, 'sharing'],
    queryFn: ({ signal }) => request('get', '/api/albums/{id}/sharing', { params: { id }, signal }),
  })

export const allowAlbumDownloads = (id: string, allowDownloads: boolean) =>
  request('put', '/api/albums/{id}/sharing', { params: { id }, body: { allowDownloads } })

/** Shares an album with somebody, or changes what they may do in it. */
export const putAlbumMember = (id: string, userId: string, member: AlbumMemberUpdate) =>
  request('put', '/api/albums/{id}/members/{userId}', { params: { id, userId }, body: member })

/** Takes somebody out of an album along with what they added, or leaves it. */
export const removeAlbumMember = (id: string, userId: string) =>
  request('delete', '/api/albums/{id}/members/{userId}', { params: { id, userId } })

/** The criteria of a smart album of the user's as they stand now. */
export const albumCriteriaQuery = (id: string) =>
  queryOptions({
    queryKey: ['albums', id, 'criteria'],
    queryFn: ({ signal }) => request('get', '/api/albums/{id}/criteria', { params: { id }, signal }),
  })

/** What a smart album with this rule would show; nothing is saved. */
export const albumPreviewQuery = (rule: AlbumRule) =>
  queryOptions({
    queryKey: ['albums', 'preview', rule],
    queryFn: ({ signal }) => request('post', '/api/albums/preview', { body: { rule }, signal }),
  })

/** The cameras of the user's photos, the one with the most first. */
export const camerasQuery = queryOptions({
  queryKey: ['timeline', 'cameras'],
  queryFn: ({ signal }) => request('get', '/api/cameras', { query: { scope: 'all' }, signal }),
})

/** The keywords of the user's photos, the one with the most first. */
export const keywordsQuery = queryOptions({
  queryKey: ['timeline', 'keywords'],
  queryFn: ({ signal }) => request('get', '/api/keywords', { query: { scope: 'all' }, signal }),
})

/** What an album holds, in `order`. */
export const albumItemsQuery = (id: string, order: AlbumOrder) =>
  infiniteQueryOptions({
    queryKey: ['albums', id, 'assets', order],
    queryFn: ({ pageParam, signal }) =>
      request('get', '/api/albums/{id}/assets', {
        params: { id },
        // The oldest first is the server's default and goes unnamed.
        query: { order: order === 'oldest' ? undefined : order, offset: pageParam, limit: PAGE_SIZE },
        signal,
      }),
    initialPageParam: 0,
    getNextPageParam: nextOffset,
  })

const albumAssetPath = (album: string, id: string) =>
  `/api/albums/${encodeURIComponent(album)}/assets/${encodeURIComponent(id)}`

const linkAssetPath = (token: string, id: string) =>
  `/api/public/links/${encodeURIComponent(token)}/assets/${encodeURIComponent(id)}`

/** The album behind a link, for a visitor without an account. */
export const linkAlbumQuery = (token: string) =>
  queryOptions({
    queryKey: ['link', token],
    queryFn: ({ signal }) => request('get', '/api/public/links/{token}', { params: { token }, signal }),
  })

/** The assets of the album behind a link, in the album's order. */
export const linkAssetsQuery = (token: string) =>
  infiniteQueryOptions({
    queryKey: ['link', token, 'assets'],
    queryFn: ({ pageParam, signal }) =>
      request('get', '/api/public/links/{token}/assets', {
        params: { token },
        query: { offset: pageParam, limit: PAGE_SIZE },
        signal,
      }),
    initialPageParam: 0,
    getNextPageParam: nextOffset,
  })

/** Checks a link's password; the browser then holds a cookie that opens the link for a while. */
export const unlockLink = (token: string, password: string) =>
  request('post', '/api/public/links/{token}/unlock', { params: { token }, body: { password } })

const mediaUrls = (pathOf: (id: string) => string) => ({
  thumbnail: (id: string, version?: string | null) => versioned(`${pathOf(id)}/thumbnail`, version),
  preview: (id: string, version?: string | null) => versioned(`${pathOf(id)}/preview`, version),
  video: (id: string, codecs: readonly string[], extent: VideoExtent, quality?: VideoQuality) =>
    videoOf(pathOf(id), codecs, extent, quality),
})

/** Where the images and videos come from that the user sees through an album alone. */
export const albumMediaUrls = (album: string) => mediaUrls((id) => albumAssetPath(album, id))

/** The original of an asset the user sees through an album alone, as a download. */
export const albumOriginalUrl = (album: string, id: string) => `${albumAssetPath(album, id)}/original`

/** Where the images and videos of a link's assets come from. */
export const linkMediaUrls = (token: string) => mediaUrls((id) => linkAssetPath(token, id))

/** The original of a link's asset, as a download; only when the link allows downloads. */
export const linkOriginalUrl = (token: string, id: string) => `${linkAssetPath(token, id)}/original`

/** How much guests sent, and whether links may take anything at all. */
export const guestSummaryQuery = queryOptions({
  queryKey: ['guests', 'summary'],
  queryFn: ({ signal }) => request('get', '/api/guest-files', { query: { limit: 1 }, signal }),
  select: ({ enabled, waiting, refused }) => ({ enabled, waiting, refused }),
})

/** What guests sent through links to the user's albums, by batch, the latest first. */
export const guestFilesQuery = (show: GuestFileFilter) =>
  infiniteQueryOptions({
    queryKey: ['guests', 'files', show],
    queryFn: ({ pageParam, signal }) =>
      request('get', '/api/guest-files', { query: { show, offset: pageParam, limit: PAGE_SIZE }, signal }),
    initialPageParam: 0,
    getNextPageParam: nextOffset,
  })

export const guestMediaUrls = mediaUrls((id) => `/api/guest-files/${encodeURIComponent(id)}`)

export const acceptGuestFiles = (fileIds: string[]) => request('post', '/api/guest-files/accept', { body: { fileIds } })

export const refuseGuestFiles = (fileIds: string[]) => request('post', '/api/guest-files/refuse', { body: { fileIds } })

export const restoreGuestFiles = (fileIds: string[]) =>
  request('post', '/api/guest-files/restore', { body: { fileIds } })

export const deleteGuestFiles = (fileIds: string[]) => request('post', '/api/guest-files/delete', { body: { fileIds } })

/** All that is asked of the area of what the user hides is below this key, so that it can be dropped at once. */
export const HIDDEN_KEY = ['hidden']

/** What the user hides, the newest first; refused while the area is closed. */
export const hiddenQuery = infiniteQueryOptions({
  queryKey: [...HIDDEN_KEY, 'assets'],
  queryFn: ({ pageParam, signal }) =>
    request('get', '/api/hidden/assets', { query: { offset: pageParam, limit: PAGE_SIZE }, signal }),
  initialPageParam: 0,
  getNextPageParam: nextOffset,
  gcTime: 0,
})

const hiddenPath = (id: string) => `/api/hidden/assets/${encodeURIComponent(id)}`

export const hiddenMediaUrls = mediaUrls(hiddenPath)

export const hiddenOriginalUrl = (id: string) => `${hiddenPath(id)}/original`

/** Keeps the area open for another while; refused once it is closed. */
export const keepHiddenOpen = () => request('get', '/api/hidden/assets', { query: { limit: 1 } })

/** Closes the area, also while the page that asks for it goes away. */
export const closeHidden = () =>
  fetch('/api/hidden/open', { method: 'DELETE', credentials: 'same-origin', keepalive: true })

export const unhideAssets = (assetIds: string[]) => request('post', '/api/hidden/assets/unhide', { body: { assetIds } })

export const trashHidden = (assetIds: string[]) => request('post', '/api/hidden/assets/trash', { body: { assetIds } })

export const restoreHidden = (assetIds: string[]) =>
  request('post', '/api/hidden/assets/restore', { body: { assetIds } })

export const deleteHidden = (assetIds: string[]) => request('post', '/api/hidden/assets/delete', { body: { assetIds } })

/** The stars and keywords of assets, which are as many as a command takes. */
export const assetLabels = (assetIds: string[]): Promise<AssetLabels[]> =>
  request('post', '/api/assets/labels', { body: { assetIds } })

/** What hiding the assets comes to, which are as many as a command takes. */
export const previewHiding = (assetIds: string[]): Promise<HidingPreview> =>
  request('post', '/api/hidden/preview', { body: { assetIds } })

/** Whether links may let guests add photos, for admins. */
export const guestAccessQuery = queryOptions({
  queryKey: ['admin', 'guests'],
  queryFn: ({ signal }) => request('get', '/api/admin/guest-uploads', { signal }),
})

export const updateGuestAccess = (enabled: boolean) =>
  request('patch', '/api/admin/guest-uploads', { body: { enabled } })

/** The trash of the user's libraries, most recently trashed first; with a notice, only what it names. */
export const trashQuery = (notice?: string) =>
  infiniteQueryOptions({
    queryKey: ['trash', notice ?? 'all'],
    queryFn: ({ pageParam, signal }) =>
      request('get', '/api/trash', { query: { offset: pageParam, limit: PAGE_SIZE, notice }, signal }),
    initialPageParam: 0,
    getNextPageParam: nextOffset,
  })

/** Notices are read a few at a time; most users have none. */
const NOTICE_PAGE_SIZE = 20

/** What others put in the trash of the user's contributions, newest first, with how many ask for attention. */
export const noticesQuery = infiniteQueryOptions({
  queryKey: ['notices'],
  queryFn: ({ pageParam, signal }) =>
    request('get', '/api/me/notices', { query: { offset: pageParam, limit: NOTICE_PAGE_SIZE }, signal }),
  initialPageParam: 0,
  getNextPageParam: (last: { hasMore: boolean }, pages: readonly unknown[]) =>
    last.hasMore ? pages.length * NOTICE_PAGE_SIZE : undefined,
})

export const markNoticesSeen = (noticeIds: readonly string[]) =>
  request('post', '/api/me/notices/seen', { body: { noticeIds: [...noticeIds] } })

/** What the user hid from the sidebar. Not worth a wait when it fails, as the sidebar then shows everything. */
export const navigationQuery = queryOptions({
  queryKey: ['navigation'],
  queryFn: ({ signal }) => request('get', '/api/me/navigation', { signal }),
  retry: false,
})

export const replaceNavigation = (settings: NavigationSettings) =>
  request('put', '/api/me/navigation', { body: settings })

export const noticeSettingsQuery = queryOptions({
  queryKey: ['notices', 'settings'],
  queryFn: ({ signal }) => request('get', '/api/me/notice-settings', { signal }),
})

export const replaceNoticeSettings = (settings: NoticeSettings) =>
  request('put', '/api/me/notice-settings', { body: settings })

/**
 * The memories of `date` (`YYYY-MM-DD`), with the day they are of. Under `timeline`, so every change to the library
 * refreshes them. A failure is not retried: the timeline waits for the first answer and does without them.
 */
export const memoriesQuery = (scope: TimelineScope, date: string) =>
  queryOptions({
    queryKey: ['timeline', 'memories', scope, date],
    queryFn: async ({ signal }) => ({
      date,
      memories: await request('get', '/api/memories', { query: { scope, date }, signal }),
    }),
    retry: false,
  })

/** The assets of a memory, newest first. */
export const memoryAssetsQuery = ({ date, year, scope }: MemoryOf) =>
  infiniteQueryOptions({
    queryKey: ['timeline', 'memories', scope, date, year],
    queryFn: ({ pageParam, signal }) =>
      request('get', '/api/memories/{year}', {
        params: { year },
        query: { scope, date, offset: pageParam, limit: PAGE_SIZE },
        signal,
      }),
    initialPageParam: 0,
    getNextPageParam: nextOffset,
  })

const SEARCH_PAGE_SIZE = 100

/** The assets that match a search, the best match first. Under `timeline`, so every change to the library refreshes it. */
export const searchQuery = (search: SearchOf) =>
  infiniteQueryOptions({
    queryKey: ['timeline', 'search', search],
    queryFn: ({ pageParam, signal }) =>
      request('post', '/api/search', { body: searchBody(search, pageParam, SEARCH_PAGE_SIZE), signal }),
    initialPageParam: 0,
    getNextPageParam: (last, pages) => {
      const loaded = pages.reduce((count, page) => count + page.assets.length, 0)
      return last.assets.length > 0 && loaded < last.total ? loaded : undefined
    },
  })

/** How far reading what a search goes by is, asked for again until all is read. */
export const searchProgressQuery = (scope: TimelineScope) =>
  queryOptions({
    queryKey: ['search-progress', scope],
    queryFn: ({ signal }) => request('get', '/api/search/progress', { query: { scope }, signal }),
    refetchInterval: ({ state: { data } }) => (data?.pictures || data?.texts ? PROGRESS_INTERVAL : false),
  })

/** The user's own presets; nobody else sees them. */
export const presetsQuery = queryOptions({
  queryKey: ['presets'],
  queryFn: ({ signal }) => request('get', '/api/presets', { signal }),
})

export const createPreset = (body: PresetCreate) => request('post', '/api/presets', { body })

/** Reads presets out of a file; names that it has in several languages are taken in `language`. */
export const importPresets = (file: File, language: string) => sendFile('/api/presets/import', { language }, file)

export const renamePreset = (id: string, body: PresetRename) =>
  request('patch', '/api/presets/{id}', { params: { id }, body })

export const movePresets = (body: PresetMove) => request('post', '/api/presets/move', { body })

export const deletePresets = (presetIds: string[]) => request('post', '/api/presets/delete', { body: { presetIds } })

/** Every edit a photo ever had. Under the asset, so what changes its edit refreshes it. */
export const editHistoryQuery = (assetId: string) =>
  queryOptions({
    queryKey: ['assets', assetId, 'edits'],
    queryFn: ({ signal }) => request('get', '/api/assets/{id}/edits', { params: { id: assetId }, signal }),
  })

/** Every trim a video ever had. Under the asset, so what trims it refreshes it. */
export const trimHistoryQuery = (assetId: string) =>
  queryOptions({
    queryKey: ['assets', assetId, 'trims'],
    queryFn: ({ signal }) => request('get', '/api/assets/{id}/trims', { params: { id: assetId }, signal }),
  })

/** The most presets the server fits at once. */
const MAX_FITTED_PRESETS = 50

/**
 * What light and colour of a photo become with the correction, with the built-in looks or with presets, those in parts.
 * `edit` has light and colour without a style. Under the asset, so another file of it refreshes it.
 */
export const fittedStylesQuery = (assetId: string, edit: PhotoEdit, looks: boolean, presetIds: readonly string[]) =>
  infiniteQueryOptions({
    queryKey: ['assets', assetId, 'fitted', edit, looks, presetIds],
    queryFn: ({ pageParam, signal }) =>
      request('post', '/api/assets/{id}/fitted', {
        params: { id: assetId },
        body: { edit, looks, presetIds: presetIds.slice(pageParam, pageParam + MAX_FITTED_PRESETS) },
        signal,
      }),
    initialPageParam: 0,
    getNextPageParam: (_last, _pages, start) =>
      start + MAX_FITTED_PRESETS < presetIds.length ? start + MAX_FITTED_PRESETS : undefined,
    staleTime: Infinity,
  })

/** The user's imports, newest first. */
export const importsQuery = queryOptions({
  queryKey: ['imports'],
  queryFn: ({ signal }) => request('get', '/api/imports', { signal }),
})

/** Opens an import of uploaded files, or has a folder on the server looked through. */
export const createImport = (body: ImportCreate) => request('post', '/api/imports', { body })

export const deleteImport = (id: string) => request('delete', '/api/imports/{id}', { params: { id } })

export const scanImport = (id: string) => request('post', '/api/imports/{id}/scan', { params: { id } })

export const startImport = (id: string, options: ImportOptions) =>
  request('post', '/api/imports/{id}/start', { params: { id }, body: options })

export const pauseImport = (id: string) => request('post', '/api/imports/{id}/pause', { params: { id } })

export const resumeImport = (id: string) => request('post', '/api/imports/{id}/resume', { params: { id } })

export const cancelImport = (id: string) => request('post', '/api/imports/{id}/cancel', { params: { id } })

export const undoImport = (id: string) => request('post', '/api/imports/{id}/undo', { params: { id } })

/** What an import left out and why. */
export const importReportQuery = (id: string) =>
  infiniteQueryOptions({
    queryKey: ['imports', id, 'report'],
    queryFn: ({ pageParam, signal }) =>
      request('get', '/api/imports/{id}/report', { params: { id }, query: { after: pageParam }, signal }),
    initialPageParam: 0,
    getNextPageParam: (last) => last.next ?? undefined,
  })

export async function wholeImportReport(id: string): Promise<ImportRemark[]> {
  const remarks: ImportRemark[] = []
  let after: number | null | undefined = 0
  while (typeof after === 'number') {
    const page: ImportReport = await request('get', '/api/imports/{id}/report', { params: { id }, query: { after } })
    remarks.push(...page.remarks)
    after = page.next
  }
  return remarks
}

/** The folders in `path` below the folder the server offers for imports. */
export const importFoldersQuery = (path: string) =>
  queryOptions({
    queryKey: ['import-folders', path],
    queryFn: ({ signal }) => request('get', '/api/imports/folders', { query: { path }, signal }),
  })

export const importFolderQuery = queryOptions({
  queryKey: ['admin', 'import-folder'],
  queryFn: ({ signal }) => request('get', '/api/admin/import-folder', { signal }),
})

export const updateImportFolder = (body: ImportFolderUpdate) => request('patch', '/api/admin/import-folder', { body })
