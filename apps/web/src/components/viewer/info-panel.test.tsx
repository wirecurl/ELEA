import { screen, waitFor, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import type { AssetResource } from '@/lib/api/schema.gen'
import { formatBytes } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { renderApp } from '@/test/app'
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
      m.info_camera(),
      m.info_dimensions(),
      m.info_library(),
      m.info_files(),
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
