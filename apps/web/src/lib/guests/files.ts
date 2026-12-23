/** What the server takes from guests: the formats of phones and cameras that browsers can show. */
const TYPES = new Set([
  'image/jpeg',
  'image/png',
  'image/webp',
  'image/heic',
  'image/heif',
  'image/avif',
  'video/mp4',
  'video/quicktime',
  'video/x-m4v',
  'video/3gpp',
  'video/3gpp2',
])
/** For browsers that do not know the type of a file, or call it something else. */
const EXTENSIONS = new Set(['jpg', 'jpeg', 'png', 'webp', 'heic', 'heif', 'avif', 'mp4', 'mov', 'm4v', '3gp', '3g2'])

/** What the picker offers. An iPhone hands out HEIC as it is only where it is named. */
export const GUEST_FILES = [...TYPES, ...[...EXTENSIONS].map((extension) => `.${extension}`)].join(',')

/** Whether the server may take the file, so nobody waits for one it refuses in the end. It looks into it itself. */
export const mayBeSent = (file: File) =>
  TYPES.has(file.type.toLowerCase()) || EXTENSIONS.has(file.name.slice(file.name.lastIndexOf('.') + 1).toLowerCase())
