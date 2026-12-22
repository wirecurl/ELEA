import { queryOptions } from '@tanstack/react-query'

import { request } from './client'
import type {
  InvitationAccept,
  InvitationCreate,
  PasswordChange,
  SessionCreate,
  SettingsUpdate,
  UserUpdate,
} from './schema.gen'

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

/** Creates the account and signs it in; answers with the new user. */
export const acceptInvitation = (token: string, body: InvitationAccept) =>
  request('post', '/api/invitations/{token}/accept', { params: { token }, body })

export const devicesQuery = queryOptions({
  queryKey: ['devices'],
  queryFn: ({ signal }) => request('get', '/api/devices', { signal }),
})

export const revokeDevice = (id: string) => request('delete', '/api/devices/{id}', { params: { id } })

/** Signs out the user's other web sessions; devices stay signed in. */
export const changePassword = (body: PasswordChange) => request('post', '/api/me/password', { body })

export const settingsQuery = queryOptions({
  queryKey: ['admin', 'settings'],
  queryFn: ({ signal }) => request('get', '/api/admin/settings', { signal }),
})

export const updateSettings = (body: SettingsUpdate) => request('patch', '/api/admin/settings', { body })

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
