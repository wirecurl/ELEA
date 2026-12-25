import type { ReactNode } from 'react'

import { Button } from '@/components/ui/button'
import { Dialog, DialogClose, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { formatCount } from '@/lib/format'
import type { ImportResult } from '@/lib/preset-import'
import { notesOf } from '@/lib/presets'
import { m } from '@/paraglide/messages'

/** Says what an import gave: how many presets, which files failed and why, and what each preset leaves out. */
export function ImportResultDialog({
  open,
  onOpenChange,
  result,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  result: ImportResult | undefined
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="flex flex-col sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{m.presets_result_title()}</DialogTitle>
        </DialogHeader>
        {result && <Result result={result} />}
        <DialogFooter>
          <DialogClose render={<Button />}>{m.ui_close()}</DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function Result({ result: { presets, existing, updated, ignored, failed } }: { result: ImportResult }) {
  const partly = presets.filter(({ notes }) => notes.length > 0)
  const counted = (count: number, text: (inputs: { count: number; shown: string }) => string) =>
    count > 0 && <p>{text({ count, shown: formatCount(count) })}</p>
  return (
    <div className="-mx-1 flex flex-col gap-5 px-1 text-sm tall:min-h-0 tall:overflow-y-auto">
      <div className="flex flex-col gap-1">
        {presets.length === 0 && updated === 0 && existing === 0 && <p>{m.presets_result_none()}</p>}
        {counted(presets.length, m.presets_result_new)}
        {counted(updated, m.presets_result_updated)}
        {counted(existing, m.presets_result_existing)}
        {counted(ignored, m.presets_result_ignored)}
      </div>
      {failed.length > 0 && (
        <Part title={m.presets_result_failed()}>
          {failed.map(({ file, reason }, index) => (
            <Line key={index} name={file} texts={[reason]} />
          ))}
        </Part>
      )}
      {partly.length > 0 && (
        <Part title={m.presets_result_notes()}>
          {partly.map(({ id, name, notes }) => (
            <Line key={id} name={name} texts={notesOf(notes)} />
          ))}
        </Part>
      )}
    </div>
  )
}

const Part = ({ title, children }: { title: string; children: ReactNode }) => (
  <section className="flex flex-col gap-2">
    <h3 className="font-medium">{title}</h3>
    <ul className="flex flex-col gap-3">{children}</ul>
  </section>
)

const Line = ({ name, texts }: { name: string; texts: readonly string[] }) => (
  <li className="flex flex-col gap-0.5">
    <span className="wrap-anywhere">{name}</span>
    <span className="text-xs text-pretty text-muted-foreground">{texts.join(' ')}</span>
  </li>
)
