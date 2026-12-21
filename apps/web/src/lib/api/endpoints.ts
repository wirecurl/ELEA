import { queryOptions } from '@tanstack/react-query'

import { requestEmpty, requestJson } from './client'
import { type AcceptInvitationRequest, decodeInvitation, decodeMe, decodeServerInfo, type SignInRequest } from './types'

const invitationPath = (token: string) => `/api/invitations/${encodeURIComponent(token)}`

export const serverInfoQuery = queryOptions({
  queryKey: ['server'],
  queryFn: ({ signal }) => requestJson('/api/server', decodeServerInfo, { signal }),
})

export const meQuery = queryOptions({
  queryKey: ['me'],
  queryFn: ({ signal }) => requestJson('/api/me', decodeMe, { signal }),
})

export const invitationQuery = (token: string) =>
  queryOptions({
    queryKey: ['invitations', token],
    queryFn: ({ signal }) => requestJson(invitationPath(token), decodeInvitation, { signal }),
    // Checked once; a refetch must not swap a half-filled form for an error. Accepting reports any change.
    staleTime: Infinity,
  })

export const signIn = (body: SignInRequest) => requestEmpty('/api/auth/session', { method: 'POST', body })

export const signOut = () => requestEmpty('/api/auth/session', { method: 'DELETE' })

/** Creates the account and signs it in; answers with the new user. */
export const acceptInvitation = (token: string, body: AcceptInvitationRequest) =>
  requestJson(`${invitationPath(token)}/accept`, decodeMe, { method: 'POST', body })
