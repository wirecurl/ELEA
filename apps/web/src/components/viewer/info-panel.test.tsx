import { screen, waitFor, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import type { Asset, AssetResource } from '@/lib/api/schema.gen'
import { formatBytes } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { renderApp } from '@/test/app'
import { applied, commandsIn, json } from '@/test/api'
import { api, edited, editorEnvironment, photo, rendering, viewer } from '@/test/photo-editor'
import { detail } from '@/test/timeline'

editorEnvironment()

const [file] = detail(photo).resources
if (!file) throw new Error('no file')
const resource = (extra: Partial<AssetResource>): AssetResource => ({ ...file, ...extra })

async function openInfo(...mocked: Parameters<typeof api>) {
  api(...mocked)
  const { user } = renderApp('/photos/a')
  await viewer()
  await user.keyboard('i')
  const info = await screen.findByRole('complementary', { name: m.viewer_info() })
  await within(info).findByText(m.info_files())
  return { user, info, count: (text: string) => (info.textContent ?? '').split(text).length - 1 }
}

describe('the info', () => {
  it('says the size of a photo once', async () => {
    const { info, count } = await openInfo()
    const size = m.info_pixels({ width: 3000, height: 2000 })
    expect(within(info).getByText([size, 'JPEG', formatBytes(file.size)].join(' · '))).toBeTruthy()
    expect([count(size), count(formatBytes(file.size))]).toEqual([1, 1])
    expect(within(info).getByRole('link', { name: m.info_download_file({ name: 'a.jpg' }) })).toBeTruthy()
  })

  it('gives the size of the picture an edit left, and that of the file with the file', async () => {
    const { info, count } = await openInfo(edited())
    const size = m.info_pixels({ width: rendering.width, height: rendering.height })
    expect(within(info).getByText([size, formatBytes(rendering.size)].join(' · '))).toBeTruthy()
    expect([count(size), count(formatBytes(rendering.size)), count(formatBytes(file.size))]).toEqual([1, 1, 1])
  })

  it('goes from what people look for to the files', async () => {
    const { info } = await openInfo(null, {}, { camera: { make: 'FUJIFILM', model: 'X-T5', lens: null } })
    expect([...info.querySelectorAll('dt')].map((term) => term.textContent)).toEqual([
      m.info_people(),
      m.info_taken(),
      m.info_location(),
      m.info_labels(),
      m.info_camera(),
      m.info_dimensions(),
      m.info_library(),
      m.info_files(),
    ])
  })

  it('says quietly that there are no stars or keywords, else shows them', async () => {
    const { info } = await openInfo()
    expect(within(info).getByText(m.labels_none())).toBeTruthy()
  })

  it('leads from a keyword to the photos that have it', async () => {
    const { info } = await openInfo(null, {}, { rating: 3, keywords: ['Am See', 'Zoo'] })
    expect(within(info).getByRole('img', { name: m.rating_stars({ count: 3 }) })).toBeTruthy()
    expect(within(info).queryByText(m.labels_none())).toBeNull()
    const link = within(info).getByRole('link', { name: 'Am See' })
    expect(new URL(link.getAttribute('href') ?? '', location.href).searchParams.get('keywords')).toBe('["Am See"]')
  })

  it('changes stars and keywords at once, new ones too, and stays with the photo meanwhile', async () => {
    let labels: Partial<Asset> = { rating: 3, keywords: ['Zoo'] }
    const calls = api(null, {
      'GET /api/assets/a': () => json(200, detail(photo, labels)),
      'GET /api/keywords?scope=all': () => json(200, [{ name: 'Strand', assetCount: 9 }]),
      'POST /api/commands': (call) => {
        const command = commandsIn([call])[0]
        if (command?.type === 'setRating') labels = { ...labels, rating: command.rating }
        if (command?.type === 'changeKeywords') {
          const { add = [], remove = [] } = command
          labels = {
            ...labels,
            keywords: [...(labels.keywords ?? []), ...add].filter((name) => !remove.includes(name)),
          }
        }
        return applied(call)
      },
    })
    const { user } = renderApp('/photos/a')
    await viewer()
    await user.keyboard('i')
    await user.click(await screen.findByRole('button', { name: m.labels_edit() }))
    const editor = await screen.findByRole('dialog', { name: m.info_labels() })
    const star = (count: number) => within(editor).getByRole('button', { name: m.rating_stars({ count }) })

    expect(star(3).getAttribute('aria-pressed')).toBe('true')
    await user.click(star(5))
    await user.click(star(5))
    const field = within(editor).getByRole('combobox', { name: m.keywords() })
    await user.type(field, 'zoo')
    expect(screen.queryByRole('option', { name: m.chip_create({ name: 'zoo' }) })).toBeNull()
    await user.clear(field)
    await user.type(field, 'stra')
    await user.click(await screen.findByRole('option', { name: 'Strand' }))
    await user.type(field, 'Ein  Boot ')
    await user.click(await screen.findByRole('option', { name: m.chip_create({ name: 'Ein Boot' }) }))
    await user.click(within(editor).getByRole('button', { name: m.keyword_remove({ name: 'Zoo' }) }))

    expect(commandsIn(calls)).toEqual([
      { type: 'setRating', assetIds: ['a'], rating: 5 },
      { type: 'setRating', assetIds: ['a'], rating: null },
      { type: 'changeKeywords', assetIds: ['a'], add: ['Strand'], remove: [] },
      { type: 'changeKeywords', assetIds: ['a'], add: ['Ein Boot'], remove: [] },
      { type: 'changeKeywords', assetIds: ['a'], add: [], remove: ['Zoo'] },
    ])
  })

  it('names the guest who sent the photo, as a guest', async () => {
    const { info } = await openInfo(null, {}, { guestName: '<i>Lena</i>' })
    expect(within(info).getByText(m.info_guest({ name: '<i>Lena</i>' }))).toBeTruthy()
  })

  it('folds up more than two files', async () => {
    const resources = [
      resource({ id: 'r1', size: 1_000_000, originalFilename: 'IMG_1.HEIC' }),
      resource({ id: 'r2', size: 2_000_000, originalFilename: 'IMG_1.MOV', role: 'pairedVideo' }),
      resource({ id: 'r3', size: 3_000_000, originalFilename: 'IMG_1.AAE', role: 'adjustmentData' }),
    ]
    const { user, info } = await openInfo(null, {}, { resources })
    expect(within(info).queryByText('IMG_1.MOV')).toBeNull()

    await user.click(within(info).getByRole('button', { name: /6/ }))
    await waitFor(() => expect(within(info).getByText('IMG_1.MOV')).toBeTruthy())
    expect(within(info).getAllByRole('link', { name: /IMG_1/ })).toHaveLength(3)
  })
})
