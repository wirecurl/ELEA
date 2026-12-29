import { describe, expect, it } from 'vitest'

import type { AlbumLink } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

import {
  createRequest,
  draftOf,
  expiryOf,
  expiryState,
  LINKING,
  type LinkDraft,
  localDay,
  updateRequest,
} from './album-links'

const TODAY = '2026-12-22'

const NOW = new Date(2026, 11, 22, 15)

const fresh = draftOf(undefined, NOW)
const blank: LinkDraft = { ...fresh, expires: false }

const saved: AlbumLink = {
  id: '01890a5d-ac96-774b-bcce-b302099a8300',
  label: 'Grandma',
  createdAt: '2026-12-01T10:00:00Z',
  expiresAt: expiryOf('2027-01-31'),
  hasPassword: true,
  allowDownloads: false,
  originals: false,
  access: 'view',
}

describe('a new link', () => {
  it('expires in 30 days unless its owner decides otherwise', () => {
    expect(createRequest(fresh, TODAY, LINKING).request?.expiresAt).toBe(expiryOf('2027-01-21'))
    expect(createRequest({ ...fresh, expires: false }, TODAY, LINKING).request?.expiresAt).toBeNull()
  })

  it('leaves out what was not filled in', () => {
    expect(createRequest(blank, TODAY, LINKING)).toEqual({
      request: {
        label: null,
        expiresAt: null,
        password: null,
        allowDownloads: false,
        originals: false,
        access: 'view',
      },
    })
  })

  it('takes a trimmed label, the end of the chosen day, a password and downloads', () => {
    const draft = {
      label: '  Grandma ',
      expires: true,
      expiryDay: TODAY,
      protect: true,
      password: 'a long secret',
      allowDownloads: true,
      originals: true,
      access: 'viewAndAdd' as const,
    }
    expect(createRequest(draft, TODAY, LINKING).request).toEqual({
      label: 'Grandma',
      expiresAt: expiryOf(TODAY),
      password: 'a long secret',
      allowDownloads: true,
      originals: true,
      access: 'viewAndAdd',
    })
  })

  it('gives originals only when its owner chose them, and says nothing of it to a server that does not know', () => {
    const downloads = { ...blank, allowDownloads: true }
    expect(createRequest(downloads, TODAY, LINKING).request?.originals).toBe(false)
    expect(createRequest({ ...downloads, originals: true }, TODAY, 0).request).not.toHaveProperty('originals')
    expect(createRequest({ ...blank, originals: true }, TODAY, LINKING).request?.originals).toBe(false)
  })

  it('allows no downloads where nothing is shown', () => {
    const draft: LinkDraft = { ...blank, allowDownloads: true, access: 'add' }
    expect(createRequest(draft, TODAY, LINKING).request).toMatchObject({ access: 'add', allowDownloads: false })
  })

  it('refuses a past day, a short password and a long label', () => {
    expect(createRequest({ ...blank, expires: true, expiryDay: '2026-12-21' }, TODAY, LINKING).errors?.expiryDay).toBe(
      m.link_expiry_past(),
    )
    expect(createRequest({ ...blank, protect: true, password: 'short' }, TODAY, LINKING).errors?.password).toBe(
      m.account_password_too_short({ min: '10' }),
    )
    expect(createRequest({ ...blank, label: 'x'.repeat(101) }, TODAY, LINKING).errors?.label).toBe(
      m.link_label_invalid(),
    )
    expect(createRequest({ ...blank, label: 'a\u0007b' }, TODAY, LINKING).errors?.label).toBe(m.link_label_invalid())
    expect(createRequest({ ...blank, label: 'x'.repeat(100) }, TODAY, LINKING).errors).toBeUndefined()
  })
})

describe('a changed link', () => {
  it('sends nothing when nothing changed, and keeps the password when its field stays empty', () => {
    expect(updateRequest(draftOf(saved, NOW), saved, TODAY)).toEqual({ request: {} })
  })

  it('sends only the fields that changed, with null for what was removed', () => {
    const draft = { ...draftOf(saved, NOW), label: ' ', expires: false, protect: false, allowDownloads: true }
    expect(updateRequest(draft, saved, TODAY).request).toEqual({
      label: null,
      expiresAt: null,
      password: null,
      allowDownloads: true,
    })
  })

  it('sends the choice of the files alone, and nothing of it to a server that never named it', () => {
    const draft = draftOf(saved, NOW)
    expect(updateRequest({ ...draft, originals: true }, saved, TODAY).request).toEqual({ originals: true })
    const { originals: _, ...unnamed } = saved
    // What such a server sends lacks the field.
    const old = unnamed as AlbumLink
    expect(updateRequest({ ...draftOf(old, NOW), label: 'Ben' }, old, TODAY).request).toEqual({ label: 'Ben' })
  })

  it('can take the downloads from a link that no longer shows the album, but not allow them', () => {
    const draft: LinkDraft = { ...draftOf(saved, NOW), access: 'add', allowDownloads: true }
    expect(updateRequest(draft, saved, TODAY).request).toEqual({ access: 'add' })
    const generous = { ...saved, allowDownloads: true }
    expect(updateRequest(draft, generous, TODAY).request).toEqual({ access: 'add' })
    expect(updateRequest({ ...draft, allowDownloads: false }, generous, TODAY).request).toEqual({
      access: 'add',
      allowDownloads: false,
    })
  })

  it('stays without an expiry, and is offered 30 days when it gets one', () => {
    const lasting = { ...saved, expiresAt: null }
    const draft = draftOf(lasting, NOW)
    expect(updateRequest(draft, lasting, TODAY)).toEqual({ request: {} })
    expect(updateRequest({ ...draft, expires: true }, lasting, TODAY).request).toEqual({
      expiresAt: expiryOf('2027-01-21'),
    })
  })

  it('sends a new day and a new password', () => {
    const draft = { ...draftOf(saved, NOW), expiryDay: '2027-02-01', password: 'another secret' }
    expect(updateRequest(draft, saved, TODAY).request).toEqual({
      expiresAt: expiryOf('2027-02-01'),
      password: 'another secret',
    })
  })

  it('needs a password when it asks for one for the first time', () => {
    const open = { ...saved, hasPassword: false }
    expect(updateRequest({ ...draftOf(open, NOW), protect: true }, open, TODAY).errors?.password).toBe(
      m.account_password_too_short({ min: '10' }),
    )
  })

  it('keeps the day of a link that has expired, but takes no other past day', () => {
    const expired = { ...saved, expiresAt: expiryOf('2026-12-01') }
    expect(updateRequest({ ...draftOf(expired, NOW), label: 'Ben' }, expired, TODAY).request).toEqual({ label: 'Ben' })
    expect(updateRequest({ ...draftOf(expired, NOW), expiryDay: '2026-12-02' }, expired, TODAY).errors?.expiryDay).toBe(
      m.link_expiry_past(),
    )
  })
})

describe('the expiry of a link', () => {
  const stateOf = (expiresAt: string | null) => expiryState({ expiresAt }, NOW)

  it('is soon from today until a week from now, whatever the hour', () => {
    expect(stateOf(expiryOf(TODAY))).toBe('soon')
    expect(stateOf(expiryOf('2026-12-29'))).toBe('soon')
    expect(stateOf(expiryOf('2026-12-30'))).toBe('later')
  })

  it('is over at its very moment, and never comes without one', () => {
    expect(stateOf(NOW.toISOString())).toBe('expired')
    expect(stateOf(expiryOf('2026-12-21'))).toBe('expired')
    expect(stateOf(null)).toBe('never')
  })
})

it('ends a chosen day at its last second where the owner is', () => {
  const end = new Date(expiryOf('2027-03-28'))
  expect(localDay(end)).toBe('2027-03-28')
  expect([end.getHours(), end.getMinutes(), end.getSeconds()]).toEqual([23, 59, 59])
})
