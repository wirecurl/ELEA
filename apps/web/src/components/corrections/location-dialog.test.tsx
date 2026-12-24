import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Asset, Place } from '@/lib/api/schema.gen'
import { formatCoordinates, formatPlace } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { applied, commandOf, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { bucket, detail, entry, personal, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void
let restoreHeight: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(600)
  // The map measures its height as well; happy-dom lays nothing out.
  const original = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'clientHeight')
  Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get: () => 300 })
  restoreHeight = () => {
    if (original) Object.defineProperty(HTMLElement.prototype, 'clientHeight', original)
  }
})

afterEach(() => {
  restoreWidth()
  restoreHeight()
  vi.unstubAllGlobals()
})

const june = [entry('a', '2024-06', 20), entry('b', '2024-06', 10)]
const [first = entry('a', '2024-06', 20)] = june
const basel: Place = {
  id: 2_661_604,
  city: 'Basel',
  region: 'Basel-City',
  countryCode: 'CH',
  latitude: 47.55839,
  longitude: 7.57327,
}
const baden: Place = {
  ...basel,
  id: 2_661_646,
  city: 'Baden',
  region: 'Aargau',
  latitude: 47.47333,
  longitude: 8.30592,
}

function api(asset: Partial<Asset> = {}, overrides: Parameters<typeof mockApi>[0] = {}) {
  return mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 2)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, june),
    'GET /api/assets/a': () => json(200, detail(first, asset)),
    'GET /api/places/search': (call) => json(200, call.path.endsWith('=bas') ? [basel] : [basel, baden]),
    'POST /api/commands': applied,
    ...overrides,
  })
}

async function ready(...picked: string[]) {
  const { user } = renderApp('/')
  await waitFor(() => expect(document.querySelector('[data-asset-id="a"]')).toBeTruthy())
  for (const id of picked) {
    const tile = document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)
    await user.click(within(tile?.parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
  }
  await user.keyboard('l')
  const dialog = within(await screen.findByRole('dialog', { name: m.correct_location_title() }))
  return { user, dialog, map: await dialog.findByRole('region', { name: m.correct_location_map() }) }
}

const save = { name: m.ui_save() }
const pins = (map: HTMLElement) => map.querySelectorAll('.leaflet-marker-icon').length

describe('the location of several assets', () => {
  it('is a place found by its name, and undone', async () => {
    const calls = api()
    const { user, dialog, map } = await ready('a', 'b')
    expect(dialog.getByRole('button', save).hasAttribute('disabled')).toBe(true)
    expect(pins(map)).toBe(0)

    await user.type(dialog.getByRole('combobox', { name: m.correct_location_search() }), 'bas')
    await user.click(await screen.findByRole('option', { name: formatPlace(basel) }))
    await waitFor(() => expect(pins(map)).toBe(1))
    expect(dialog.getByText(new RegExp(formatPlace(basel)))).toBeTruthy()
    await user.click(dialog.getByRole('button', save))

    await screen.findByText(m.correct_location_done({ count: 2, shown: '2' }))
    expect(commandsIn(calls)).toEqual([
      { type: 'setLocation', assetIds: ['a', 'b'], latitude: basel.latitude, longitude: basel.longitude },
    ])
    // They are still where they were, so another change can follow.
    expect(screen.getByRole('toolbar', { name: m.selection_label() })).toBeTruthy()

    await user.click(screen.getByRole('button', { name: m.action_undo() }))
    await screen.findByText(m.correction_undone())
    const [change, undo] = calls.filter((call) => call.method === 'POST')
    expect(commandOf(undo).command).toEqual({ type: 'undoCorrection', commandId: commandOf(change).id })
  })

  it('is removed, or read from the files again', async () => {
    const calls = api()
    const { user, dialog } = await ready('a', 'b')
    await user.click(dialog.getByRole('button', { name: m.correct_location_remove_many() }))
    await screen.findByText(m.correct_location_removed({ count: 2, shown: '2' }))

    await user.keyboard('l')
    const again = within(await screen.findByRole('dialog', { name: m.correct_location_title() }))
    await user.click(again.getByRole('button', { name: m.correct_location_reset_many() }))
    await screen.findByText(m.correct_location_reset_done())
    expect(commandsIn(calls)).toEqual([
      { type: 'removeLocation', assetIds: ['a', 'b'] },
      { type: 'resetLocation', assetIds: ['a', 'b'] },
    ])
  })
})

describe('the location of one asset', () => {
  const location = { latitude: 48.8584, longitude: 2.2945, altitude: null }

  it('starts where it is, and takes a pin put in the middle of the map with Enter', async () => {
    const calls = api({ location, place: { ...basel, city: 'Paris' } })
    const { user, dialog, map } = await ready('a')
    await waitFor(() => expect(pins(map)).toBe(1))

    map.focus()
    await user.keyboard('{Enter}')
    expect(dialog.getAllByText(new RegExp(formatCoordinates(48.8584, 2.2945))).length).toBeGreaterThan(0)
    await user.click(dialog.getByRole('button', save))
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    expect(command?.type).toBe('setLocation')
    expect(command?.type === 'setLocation' && command.latitude).toBeCloseTo(48.8584, 3)
    expect(command?.type === 'setLocation' && command.longitude).toBeCloseTo(2.2945, 3)
  })

  it('says whose the map is, which neither sets the pin nor closes the dialog', async () => {
    api()
    const { user, dialog, map } = await ready('a')
    await user.click(dialog.getByRole('button', { name: /^© OpenMapTiles © OpenStreetMap/ }))
    const about = await screen.findByRole('dialog', { name: m.places_map_about() })
    expect(within(about).getByRole('link', { name: m.places_map_osm() })).toBeTruthy()
    expect(pins(map)).toBe(0)

    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.places_map_about() })).toBeNull())
    expect(screen.getByRole('dialog', { name: m.correct_location_title() })).toBeTruthy()
  })

  it('takes a pin where the map is clicked, wrapped into the world', async () => {
    const calls = api()
    const { user, dialog, map } = await ready('a')

    // At the lowest zoom the world is 512 pixels wide, so the right edge of 600 lies past the 180th meridian.
    fireEvent.click(map, { clientX: 590, clientY: 150 })
    await waitFor(() => expect(pins(map)).toBe(1))
    await user.click(dialog.getByRole('button', save))
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    expect(command?.type === 'setLocation' && command.longitude).toBeCloseTo((290 / 512) * 360 - 360, 3)
  })

  it('says what the file says and goes back to it', async () => {
    const calls = api({ location: null, locationCorrection: { original: location } })
    const { user, dialog } = await ready('a')

    expect(dialog.getByText(m.correction_file({ value: formatCoordinates(48.8584, 2.2945) }))).toBeTruthy()
    // There is none to remove.
    expect(dialog.queryByRole('button', { name: m.correct_location_remove() })).toBeNull()
    await user.click(dialog.getByRole('button', { name: m.correction_reset() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'resetLocation', assetIds: ['a'] }]))
  })

  it('says when no place has the name, and when the search fails', async () => {
    api(
      {},
      {
        'GET /api/places/search?name=xyz': () => json(200, []),
        'GET /api/places/search?name=xyzz': () => json(500, { error: 'internal', message: 'test' }),
      },
    )
    const { user, dialog } = await ready('a')
    const field = dialog.getByRole('combobox', { name: m.correct_location_search() })
    await user.click(field)
    await user.type(field, 'xyz')
    expect(await screen.findByText(m.correct_location_empty())).toBeTruthy()
    await user.type(field, 'z')
    expect(await screen.findByText(m.error_internal())).toBeTruthy()
  })
})

it('leaves the keys to the viewer after an undo', async () => {
  api()
  const { user } = renderApp('/photos/a')
  await screen.findByRole('button', { name: m.action_favourite() })
  await user.keyboard('l')
  const dialog = within(await screen.findByRole('dialog', { name: m.correct_location_title() }))
  await dialog.findByRole('region', { name: m.correct_location_map() })
  await user.click(dialog.getByRole('button', { name: m.correct_location_centre() }))
  await user.click(dialog.getByRole('button', save))
  await user.click(await screen.findByRole('button', { name: m.action_undo() }))
  await screen.findByText(m.correction_undone())

  await user.keyboard('l')
  expect(await screen.findByRole('dialog', { name: m.correct_location_title() })).toBeTruthy()
})

it('is corrected from the details, which say when there is none', async () => {
  api({ location: null, locationCorrection: { original: null } })
  const { user } = renderApp('/photos/a')
  await screen.findByRole('button', { name: m.action_favourite() })
  await user.keyboard('i')
  const info = within(await screen.findByRole('complementary', { name: m.viewer_info() }))
  expect(await info.findByText(m.correct_location_none())).toBeTruthy()
  expect(info.getByText(m.info_corrected_location_none())).toBeTruthy()

  await user.click(info.getByRole('button', { name: m.action_correct_location() }))
  expect(await screen.findByRole('dialog', { name: m.correct_location_title() })).toBeTruthy()
})
