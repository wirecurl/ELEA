import { readdir, readFile, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { promisify } from 'node:util'
import { constants, gzip } from 'node:zlib'

import type { Plugin } from 'vite'

const pack = promisify(gzip)

/** Smaller files fit into a packet or two either way, and a page of many is there sooner without unpacking each. */
const LEAST_PACKED = 2048

/**
 * Packs what is built once instead of on every request: the server sends `<file>.gz` to whoever takes gzip. What hardly
 * gets smaller, such as fonts, stays alone.
 */
export async function gzipFiles(dir: string): Promise<void> {
  const files = await readdir(dir, { recursive: true, withFileTypes: true })
  await Promise.all(
    files
      .filter((file) => file.isFile())
      .map(async (file) => {
        const path = join(file.parentPath, file.name)
        const plain = await readFile(path)
        if (plain.length < LEAST_PACKED) return
        const packed = await pack(plain, { level: constants.Z_BEST_COMPRESSION })
        if (packed.length < plain.length * 0.9) await writeFile(`${path}.gz`, packed)
      }),
  )
}

export function gzipBuild(): Plugin {
  return {
    name: 'gzip-build',
    apply: 'build',
    async writeBundle({ dir }) {
      if (dir === undefined) throw new Error('the build has no directory to pack')
      await gzipFiles(dir)
    },
  }
}
