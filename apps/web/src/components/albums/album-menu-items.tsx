import {
  FunnelIcon,
  Link2Icon,
  LogOutIcon,
  MaximizeIcon,
  PencilIcon,
  PlayIcon,
  Trash2Icon,
  UsersIcon,
} from 'lucide-react'
import type { ComponentType, ReactNode } from 'react'

import { m } from '@/paraglide/messages'

import type { AlbumActions } from './use-album-actions'

/** The entries of an album's menu, the same behind its button and in its context menu, which give their components. */
export function AlbumMenuItems({
  actions,
  opened = false,
  Item,
  Separator,
}: {
  actions: AlbumActions
  /** Whether the menu is on the album's own page. */
  opened?: boolean
  Item: ComponentType<{ onClick: () => void; variant?: 'destructive'; children: ReactNode }>
  Separator: ComponentType
}) {
  return (
    <>
      {!opened && (
        <Item onClick={actions.open}>
          <MaximizeIcon />
          {m.menu_open()}
        </Item>
      )}
      {actions.showSlides && (
        <Item onClick={actions.showSlides}>
          <PlayIcon />
          {m.slideshow()}
        </Item>
      )}
      {(!opened || actions.showSlides) && <Separator />}
      {actions.owned ? (
        <>
          <Item onClick={actions.rename}>
            <PencilIcon />
            {m.menu_album_rename()}
          </Item>
          {actions.smart && (
            <Item onClick={actions.editCriteria}>
              <FunnelIcon />
              {m.menu_album_criteria()}
            </Item>
          )}
          <Separator />
          <Item onClick={actions.showMembers}>
            <UsersIcon />
            {m.menu_album_members()}
          </Item>
          <Item onClick={actions.shareLink}>
            <Link2Icon />
            {m.menu_album_share()}
          </Item>
          <Separator />
          <Item variant="destructive" onClick={actions.askDelete}>
            <Trash2Icon />
            {m.menu_album_delete()}
          </Item>
        </>
      ) : (
        <>
          <Item onClick={actions.showMembers}>
            <UsersIcon />
            {m.album_members_show()}
          </Item>
          <Separator />
          <Item variant="destructive" onClick={actions.askLeave}>
            <LogOutIcon />
            {m.menu_album_leave()}
          </Item>
        </>
      )}
    </>
  )
}
