import { useSyncExternalStore } from 'react'

import { importTransport } from './api'
import { ImportUploader } from './uploader'

/** The app's one upload for an import, shared by every page. */
export const importUploads = new ImportUploader(importTransport)

export const useImportUpload = () => useSyncExternalStore(importUploads.subscribe, importUploads.current)
