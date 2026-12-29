import { NAME_MAX_LENGTH, passwordError } from '@/lib/account'
import type { AlbumLink, AlbumLinkCreate, AlbumLinkUpdate, LinkAccess } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

/** What the owner fills in for a link. Days are `YYYY-MM-DD` in the browser's time zone. */
export interface LinkDraft {
  label: string
  expires: boolean
  /** Used while `expires`. */
  expiryDay: string
  protect: boolean
  /** Empty while editing a link that keeps its password. */
  password: string
  allowDownloads: boolean
  /** Downloads are the originals, with the place and all else they tell. */
  originals: boolean
  access: LinkAccess
}

/** The level of `linking` from which on a link can give files that tell nothing. */
export const LINKING = 1

export type LinkErrors = Partial<Record<'label' | 'expiryDay' | 'password', string>>

export type Validation<R> = { errors: LinkErrors; request?: never } | { request: R; errors?: never }

/** A date's day in the browser's time zone. */
export const localDay = (date: Date) =>
  `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`

export function dateOfDay(day: string): Date {
  const [year = 1970, month = 1, date = 1] = day.split('-').map(Number)
  return new Date(year, month - 1, date)
}

/** A link chosen to expire on a day works until that day ends where the owner is. */
export function expiryOf(day: string): string {
  const end = dateOfDay(day)
  end.setHours(23, 59, 59)
  return end.toISOString()
}

const SUGGESTED_DAYS = 30
const SOON_DAYS = 7

const daysAfter = (date: Date, days: number) =>
  localDay(new Date(date.getFullYear(), date.getMonth(), date.getDate() + days))

export type Expiry = 'never' | 'later' | 'soon' | 'expired'

/** Whether a link still works at `now`; `soon` covers today and the seven days after it. */
export function expiryState({ expiresAt }: Pick<AlbumLink, 'expiresAt'>, now: Date): Expiry {
  if (!expiresAt) return 'never'
  const end = new Date(expiresAt)
  if (end <= now) return 'expired'
  return localDay(end) <= daysAfter(now, SOON_DAYS) ? 'soon' : 'later'
}

/** A new link expires unless its owner decides otherwise, so that none stays open because it was forgotten. */
export const draftOf = (link: AlbumLink | undefined, now: Date): LinkDraft => ({
  label: link?.label ?? '',
  expires: link ? Boolean(link.expiresAt) : true,
  expiryDay: link?.expiresAt ? localDay(new Date(link.expiresAt)) : daysAfter(now, SUGGESTED_DAYS),
  protect: link?.hasPassword ?? false,
  password: '',
  allowDownloads: link?.allowDownloads ?? false,
  // A server from before the choice does not name it, and then nothing is sent of it either.
  originals: link ? link.originals : false,
  access: link?.access ?? 'view',
})

/** Mirrors the server's rule for names: 1 to 100 characters after trimming, no control characters. */
function labelError(label: string): string | undefined {
  if ([...label].length > NAME_MAX_LENGTH || /\p{Cc}/u.test(label)) return m.link_label_invalid()
  return undefined
}

function expiryError(draft: LinkDraft, today: string, unchanged: boolean): string | undefined {
  if (!draft.expires || unchanged) return undefined
  return draft.expiryDay < today ? m.link_expiry_past() : undefined
}

const hasErrors = (errors: LinkErrors) => Object.values(errors).some((error) => error !== undefined)

/** `linking` is what the server says of itself; one from before the choice refuses to hear of it. */
export function createRequest(draft: LinkDraft, today: string, linking: number): Validation<AlbumLinkCreate> {
  const label = draft.label.trim()
  const errors: LinkErrors = {
    label: labelError(label),
    expiryDay: expiryError(draft, today, false),
    password: draft.protect ? passwordError(draft.password) : undefined,
  }
  if (hasErrors(errors)) return { errors }
  const allowDownloads = draft.allowDownloads && draft.access !== 'add'
  return {
    request: {
      label: label === '' ? null : label,
      expiresAt: draft.expires ? expiryOf(draft.expiryDay) : null,
      password: draft.protect ? draft.password : null,
      allowDownloads,
      access: draft.access,
      ...(linking >= LINKING && { originals: allowDownloads && draft.originals }),
    },
  }
}

/** Only what changed: a field left out stays as it is, `null` removes it. */
export function updateRequest(draft: LinkDraft, link: AlbumLink, today: string): Validation<AlbumLinkUpdate> {
  const label = draft.label.trim()
  const savedDay = link.expiresAt ? localDay(new Date(link.expiresAt)) : undefined
  const keepsExpiry = draft.expires ? draft.expiryDay === savedDay : savedDay === undefined
  const keepsPassword = draft.protect && link.hasPassword && draft.password === ''
  const errors: LinkErrors = {
    label: labelError(label),
    expiryDay: expiryError(draft, today, keepsExpiry),
    password: draft.protect && !keepsPassword ? passwordError(draft.password) : undefined,
  }
  if (hasErrors(errors)) return { errors }

  const request: AlbumLinkUpdate = {}
  if (label !== (link.label ?? '')) request.label = label === '' ? null : label
  if (!keepsExpiry) request.expiresAt = draft.expires ? expiryOf(draft.expiryDay) : null
  if (!draft.protect && link.hasPassword) request.password = null
  else if (draft.protect && !keepsPassword) request.password = draft.password
  if (draft.access !== link.access) request.access = draft.access
  // Not allowed unseen for a link that shows nothing now and may later.
  const allowDownloads = draft.allowDownloads && (draft.access !== 'add' || link.allowDownloads)
  if (allowDownloads !== link.allowDownloads) request.allowDownloads = allowDownloads
  if (draft.originals !== link.originals) request.originals = draft.originals
  return { request }
}

/** Where visitors open a link: the server's public address when it knows one, else this app's. */
export const linkUrl = (token: string, url: string | null | undefined) => url ?? `${window.location.origin}/s/${token}`
