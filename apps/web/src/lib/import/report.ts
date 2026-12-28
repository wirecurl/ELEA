import type { ImportOutcome, ImportReason, ImportRemark } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

const REASONS: Record<ImportReason, () => string> = {
  notMedia: m.import_reason_not_media,
  archiveInside: m.import_reason_archive_inside,
  otherService: m.import_reason_other_service,
  empty: m.import_reason_empty,
  broken: m.import_reason_broken,
  encrypted: m.import_reason_encrypted,
  unsupportedCompression: m.import_reason_unsupported_compression,
  unsafePath: m.import_reason_unsafe_path,
  link: m.import_reason_link,
  tooLarge: m.import_reason_too_large,
  unsupportedMedia: m.import_reason_unsupported_media,
  googleTrash: m.import_reason_google_trash,
  googleLocked: m.import_reason_google_locked,
  archivedLeftOut: m.import_reason_archived_left_out,
  othersLeftOut: m.import_reason_others_left_out,
  deletedBefore: m.import_reason_deleted_before,
  inTrash: m.import_reason_in_trash,
  motionIncluded: m.import_reason_motion_included,
  sidecarAlone: m.import_reason_sidecar_alone,
  sidecarAmbiguous: m.import_reason_sidecar_ambiguous,
  sidecarElsewhere: m.import_reason_sidecar_elsewhere,
  internal: m.import_reason_internal,
  dateDiffers: m.import_reason_date_differs,
  captionCut: m.import_reason_caption_cut,
}
const OUTCOMES: Record<ImportOutcome, () => string> = {
  imported: m.import_outcome_imported,
  skipped: m.import_outcome_skipped,
  failed: m.import_outcome_failed,
}

export const reasonText = (reason: ImportReason) => REASONS[reason]()
export const outcomeText = (outcome: ImportOutcome) => OUTCOMES[outcome]()

/** A field of a CSV file. The names are not ours: one that begins like a formula must not become one in a spreadsheet. */
function field(text: string): string {
  const harmless = /^[=+\-@\t\r]/.test(text) ? `'${text}` : text
  return `"${harmless.replaceAll('"', '""')}"`
}

/** The report as a CSV file that spreadsheets of the interface language open by itself. */
export function reportCsv(remarks: readonly ImportRemark[]): string {
  // Where the comma is the decimal separator, spreadsheets expect semicolons.
  const separator = getLocale() === 'de' ? ';' : ','
  const rows = [
    [m.import_report_path(), m.import_report_file(), m.import_report_outcome(), m.import_report_reason()],
    ...remarks.map(({ path, file, outcome, reason }) => [path, file, outcomeText(outcome), reasonText(reason)]),
  ]
  // Without the mark, Excel takes UTF-8 for the local code page.
  return `﻿${rows.map((row) => row.map(field).join(separator)).join('\r\n')}\r\n`
}
