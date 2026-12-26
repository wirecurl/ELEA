// @vitest-environment node
import { randomBytes } from 'node:crypto'
import { mkdir, mkdtemp, readdir, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { gunzipSync } from 'node:zlib'

import { afterEach, beforeEach, expect, test } from 'vitest'

import { gzipFiles } from './gzip-files.ts'

let dir: string

beforeEach(async () => {
  dir = await mkdtemp(join(tmpdir(), 'elea-gzip-'))
  await mkdir(join(dir, 'assets'))
})

afterEach(() => rm(dir, { recursive: true }))

test('puts a packed file beside each that is worth it and leaves the files as they are', async () => {
  const script = 'console.log("a photo of the sea")\n'.repeat(100)
  const font = randomBytes(4_000)
  await writeFile(join(dir, 'index.html'), script.slice(0, 2_048))
  await writeFile(join(dir, 'assets/app.js'), script)
  await writeFile(join(dir, 'assets/font.woff2'), font)
  await writeFile(join(dir, 'assets/small.js'), script.slice(0, 2_047))
  await writeFile(join(dir, 'assets/empty.css'), '')

  await gzipFiles(dir)

  expect((await readdir(dir)).sort()).toEqual(['assets', 'index.html', 'index.html.gz'])
  expect((await readdir(join(dir, 'assets'))).sort()).toEqual([
    'app.js',
    'app.js.gz',
    'empty.css',
    'font.woff2',
    'small.js',
  ])
  expect(gunzipSync(await readFile(join(dir, 'assets/app.js.gz'))).toString()).toBe(script)
  expect((await readFile(join(dir, 'assets/app.js'))).toString()).toBe(script)
  expect(await readFile(join(dir, 'assets/font.woff2'))).toEqual(font)
})
