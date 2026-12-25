import type { PresetFailure, PresetFailureReason, PresetImport } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

import { importPresets } from './api/endpoints'
import { errorMessage } from './api/errors'
import { noteNames } from './presets'

/** The kinds of files presets come in. */
export const PRESET_FILES = '.xmp,.lrtemplate,.dng,.cube,.zip'
/** The server takes no larger ones. */
const MAX_BYTES = 64 * 1024 * 1024

const FAILURES: Record<PresetFailureReason, () => string> = {
  notAPreset: m.preset_failure_not_a_preset,
  damaged: m.preset_failure_damaged,
  tooLarge: m.preset_failure_too_large,
  profile: m.preset_failure_profile,
  nothingUsable: m.preset_failure_nothing_usable,
  archive: m.preset_failure_archive,
  encrypted: m.preset_failure_encrypted,
  full: m.preset_failure_full,
}

interface FailedFile {
  file: string
  reason: string
}

/** What came of several files. */
export interface ImportResult {
  presets: PresetImport['presets']
  existing: number
  updated: number
  ignored: number
  failed: FailedFile[]
}

const reasonOf = ({ reason, notes }: PresetFailure) =>
  reason === 'nothingUsable' && notes.length > 0
    ? m.preset_failure_only({ notes: noteNames(notes) })
    : FAILURES[reason]()

const failedFile = (file: string, reason: string): ImportResult => ({
  presets: [],
  existing: 0,
  updated: 0,
  ignored: 0,
  failed: [{ file, reason }],
})

async function importFile(file: File): Promise<ImportResult> {
  if (file.size > MAX_BYTES) return failedFile(file.name, m.preset_failure_too_large())
  try {
    const { failed, ...rest } = await importPresets(file, getLocale())
    return { ...rest, failed: failed.map((failure) => ({ file: failure.file, reason: reasonOf(failure) })) }
  } catch (error) {
    return failedFile(file.name, errorMessage(error))
  }
}

/** Imports one file after the other; one that fails does not keep the others from it. */
export async function importFiles(files: readonly File[], onProgress: (done: number) => void): Promise<ImportResult> {
  const result: ImportResult = { presets: [], existing: 0, updated: 0, ignored: 0, failed: [] }
  for (const [index, file] of files.entries()) {
    onProgress(index)
    const { presets, existing, updated, ignored, failed } = await importFile(file)
    result.presets.push(...presets)
    result.existing += existing
    result.updated += updated
    result.ignored += ignored
    result.failed.push(...failed)
  }
  return result
}
