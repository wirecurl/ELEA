import type { Collection, CollectionProgress, Recognition, RecognitionState } from '@/lib/api/schema.gen'
import { isRecognised } from '@/lib/collections'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** Whether there may be more than is shown, as not every photo was looked at. */
export const isUnfinished = ({ photos }: Recognition) => photos.read < photos.total

/** How far recognising what a collection holds is; nothing for one that goes by the files. */
export const recognitionOf = (collection: Collection, progress: CollectionProgress): Recognition | undefined =>
  collection === 'qrCodes' ? progress.qrCodes : isRecognised(collection) ? progress.contents : undefined

const NOTES: Record<RecognitionState, (recognition: Recognition) => string | undefined> = {
  off: m.recognition_off,
  modelMissing: m.recognition_model_missing,
  unavailable: m.recognition_unavailable,
  working: ({ photos }) => m.recognition_working({ read: formatCount(photos.read), total: formatCount(photos.total) }),
  complete: () => undefined,
}

/** Why there may be more than is shown, or will be nothing new; nothing once every photo was looked at. */
export const recognitionNote = (recognition: Recognition) => NOTES[recognition.state](recognition)

/** The same for all of them: once where it is the same for all, and else with what it is about. */
export function recognitionNotes({ contents, qrCodes }: CollectionProgress): string[] {
  const [ofContents, ofCodes] = [recognitionNote(contents), recognitionNote(qrCodes)]
  if (ofContents !== undefined && ofContents === ofCodes) return [ofContents]
  return [
    ofContents !== undefined && m.recognition_of_contents({ note: ofContents }),
    ofCodes !== undefined && m.recognition_of_codes({ note: ofCodes }),
  ].filter((note) => note !== false)
}
