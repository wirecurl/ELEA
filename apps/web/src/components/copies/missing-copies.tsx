import { Link } from '@tanstack/react-router'
import { ImageOffIcon, Trash2Icon } from 'lucide-react'
import { useSyncExternalStore } from 'react'

import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Item, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import type { UncopiedAsset } from '@/lib/api/schema.gen'
import { formatCount, formatList } from '@/lib/format'
import { closeMissing, type Missing, showMissing, shownMissing, subscribeMissing } from '@/lib/missing-copies'
import { m } from '@/paraglide/messages'

/** How many names a message has room for. */
const NAMED = 3

const nameOf = ({ name }: UncopiedAsset) => name ?? m.copies_missing_unnamed()
const goneText = (gone: number) => m.copies_missing_gone({ count: gone, shown: formatCount(gone) })

/** The first names of what has no copy, in the message that says so, and the way to all of them. */
export function MissingNames({ missing }: { missing: Missing }) {
  const { there, gone } = missing
  const more = there.length - NAMED
  const names = there.slice(0, NAMED).map(nameOf)
  if (more > 0) names.push(m.copies_missing_more({ count: more, shown: formatCount(more) }))
  return (
    <span className="flex flex-col items-start gap-1">
      {there.length > 0 && <span className="wrap-anywhere">{formatList(names)}</span>}
      {gone > 0 && <span>{goneText(gone)}</span>}
      {there.length > 0 && (
        <Button variant="link" size="sm" className="h-auto p-0" onClick={() => showMissing(missing)}>
          {m.copies_missing_show()}
        </Button>
      )}
    </span>
  )
}

/** The dialog with everything that has no copy, wherever in the app the user is by then. */
export function MissingCopies() {
  const { missing, open } = useSyncExternalStore(subscribeMissing, shownMissing)
  return (
    <Dialog open={open} onOpenChange={(next) => next || closeMissing()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{m.copies_missing_title()}</DialogTitle>
          <DialogDescription>
            {m.copies_missing_description()}
            {missing.gone > 0 && ` ${goneText(missing.gone)}`}
          </DialogDescription>
        </DialogHeader>
        <ItemGroup className="max-h-[50vh] overflow-y-auto">
          {missing.there.map((asset) => (
            <div key={asset.id} role="listitem">
              <Item
                variant="outline"
                size="sm"
                className="flex-nowrap"
                render={
                  asset.trashed ? (
                    <Link to="/trash" onClick={closeMissing} />
                  ) : (
                    <Link to="/photos/$assetId" params={{ assetId: asset.id }} onClick={closeMissing} />
                  )
                }
              >
                <ItemMedia variant="icon">{asset.trashed ? <Trash2Icon /> : <ImageOffIcon />}</ItemMedia>
                <ItemContent className="min-w-0">
                  <ItemTitle className="wrap-anywhere">{nameOf(asset)}</ItemTitle>
                  {asset.trashed && <ItemDescription>{m.hidden_in_trash()}</ItemDescription>}
                </ItemContent>
              </Item>
            </div>
          ))}
        </ItemGroup>
      </DialogContent>
    </Dialog>
  )
}
