import { m } from '@/paraglide/messages'

/** A folder below the server's import folder, as people read it. */
export const folderName = (folder: string) => (folder === '' ? m.import_server_root() : folder.replaceAll('/', ' / '))
