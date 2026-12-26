import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Asset, AssetTextLine } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { withWindowLayout } from '@/test/layout'
import { textLine } from '@/test/photo-text'
import { bucket, detail, entry, personal } from '@/test/timeline'

beforeEach(() => withWindowLayout())

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  localStorage.clear()
})

const corners = [
  { x: 0.1, y: 0.1 },
  { x: 0.3, y: 0.1 },
  { x: 0.3, y: 0.4 },
  { x: 0.1, y: 0.4 },
]

/** Opens a photo with a code of each of `texts`. */
async function open(texts: string[], { lines = [], asset }: { lines?: AssetTextLine[]; asset?: Partial<Asset> } = {}) {
  const photo = entry('a', '2024-06', 20)
  const calls = mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 1)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, [photo]),
    'GET /api/assets/a': () => json(200, detail(photo, { traits: { qrCode: true }, ...asset })),
    'GET /api/assets/a/text': () => json(200, { lines }),
    'GET /api/assets/a/codes': () => json(200, { codes: texts.map((text) => ({ text, corners })) }),
    'GET /api/assets/a/preview': () => empty(),
  })
  const { user } = renderApp('/photos/a')
  const viewer = within(await screen.findByRole('dialog'))
  await viewer.findByRole('button', { name: m.menu_more() })
  return { calls, user, viewer }
}

/** Shows the codes and chooses the one that reads out as `name`. */
async function choose({ user, viewer }: Awaited<ReturnType<typeof open>>, name: string) {
  await user.click(await viewer.findByRole('button', { name: m.viewer_code() }))
  await user.click(viewer.getByRole('button', { name: m.viewer_code_of({ text: name }) }))
  return within(await screen.findByRole('dialog', { name: m.viewer_code() }))
}

const shown = () => document.querySelector('[data-code-text]')

describe('a QR code in a photo', () => {
  it('is marked once asked for, and leads to a page only after showing its address', async () => {
    const page = await open(['https://bank.example@evil.example/login'])
    await page.viewer.findByRole('button', { name: m.viewer_code() })
    expect(document.querySelector('[data-photo-code]')).toBeNull()

    const dialog = await choose(page, 'evil.example')
    expect(dialog.getByText(m.viewer_code_address({ host: 'evil.example' }))).toBeTruthy()
    expect(shown()?.textContent).toBe('https://bank.example@evil.example/login')
    expect(shown()?.querySelector('strong')?.textContent).toBe('evil.example')
    const link = dialog.getByRole('button', { name: m.viewer_code_open() })
    expect(['href', 'target', 'rel'].map((name) => link.getAttribute(name))).toEqual([
      'https://bank.example@evil.example/login',
      '_blank',
      'noopener noreferrer',
    ])
    await page.user.click(dialog.getByRole('button', { name: m.ui_copy() }))
    expect(await navigator.clipboard.readText()).toBe('https://bank.example@evil.example/login')
    expect(dialog.queryByText(m.viewer_code_foreign())).toBeNull()
  })

  it('warns of letters that look like others', async () => {
    // The first letter is a Cyrillic one.
    const dialog = await choose(await open(['https://аpple.example/']), 'xn--pple-43d.example')
    expect(dialog.getByText(m.viewer_code_foreign())).toBeTruthy()
  })

  it.each(['javascript:alert(1)', 'WIFI:T:WPA;S:home;P:secret;;', 'tel:+491234'])(
    'only shows and copies what is no page: %s',
    async (text) => {
      const page = await open([text])
      const dialog = await choose(page, text)
      expect(shown()?.textContent).toBe(text)
      expect(dialog.queryByRole('button', { name: m.viewer_code_open() })).toBeNull()
      expect(dialog.queryByRole('link')).toBeNull()
      await page.user.click(dialog.getByRole('button', { name: m.ui_copy() }))
      expect(await navigator.clipboard.readText()).toBe(text)
    },
  )

  it('shows characters that would hide or turn others', async () => {
    const text = 'https://example.org/‮gnp.exe'
    const dialog = await choose(await open([text]), text)
    expect(shown()?.textContent).toBe('https://example.org/U+202Egnp.exe')
    expect(dialog.queryByRole('button', { name: m.viewer_code_open() })).toBeNull()
  })

  it('says how to copy it where the browser does not', async () => {
    const page = await open(['a note'])
    const dialog = await choose(page, 'a note')
    vi.spyOn(navigator.clipboard, 'writeText').mockRejectedValue(new DOMException('denied', 'NotAllowedError'))
    await page.user.click(dialog.getByRole('button', { name: m.ui_copy() }))
    expect(await screen.findByText(m.viewer_code_copy_failed())).toBeTruthy()
  })

  it('shows with the text beside it, where only the text is copied as a whole', async () => {
    const page = await open(['one', 'two'], { lines: [textLine('Menu')] })
    await page.user.click(await page.viewer.findByRole('button', { name: m.viewer_text_and_code() }))
    expect(document.querySelectorAll('[data-photo-code]')).toHaveLength(2)
    expect(page.viewer.getByRole('group', { name: m.viewer_text() }).textContent).toBe('Menu ')
    expect(page.viewer.getByRole('button', { name: m.viewer_text_copy() })).toBeTruthy()
  })

  it('offers no text to copy without any', async () => {
    const page = await open(['one'])
    await page.user.click(await page.viewer.findByRole('button', { name: m.viewer_code() }))
    expect(page.viewer.queryByRole('button', { name: m.viewer_text_copy() })).toBeNull()
    expect(page.viewer.queryByRole('group', { name: m.viewer_text() })).toBeNull()
  })

  it('is not asked for in a photo without one', async () => {
    const { calls } = await open([], { asset: { traits: {} } })
    await waitFor(() => expect(calls.some(({ path }) => path.includes('/text'))).toBe(true))
    expect(calls.some(({ path }) => path.includes('/codes'))).toBe(false)
  })
})
