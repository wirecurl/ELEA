import { UploadIcon } from 'lucide-react'
import { useRef } from 'react'

import { Button } from '@/components/ui/button'
import { uploads } from '@/lib/upload'
import { m } from '@/paraglide/messages'

/** Browsers leave HEIC and RAW files out of `image/*` on some systems, so their extensions are named too. */
const ACCEPTED_FILES = 'image/*,video/*,.heic,.heif,.avif,.dng,.cr2,.cr3,.nef,.arw,.raf,.orf,.rw2'

/** Opens the system's file picker and queues what the user picks. */
export function UploadButton() {
  const input = useRef<HTMLInputElement>(null)
  return (
    <>
      <Button
        variant="ghost"
        className="rounded-full max-sm:size-10 max-sm:px-0"
        onClick={() => input.current?.click()}
      >
        <UploadIcon aria-hidden />
        <span className="max-sm:sr-only">{m.upload_add()}</span>
      </Button>
      {/* The file picker can be opened only through a file input; it stays hidden behind the button. */}
      <input
        ref={input}
        type="file"
        multiple
        accept={ACCEPTED_FILES}
        hidden
        onChange={(event) => {
          uploads.add(event.currentTarget.files ?? [])
          event.currentTarget.value = ''
        }}
      />
    </>
  )
}
