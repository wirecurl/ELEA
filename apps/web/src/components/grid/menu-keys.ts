import { createContext, type KeyboardEvent, type Ref, useContext, useImperativeHandle } from 'react'

/** Takes a shortcut of the menu; says whether it was one. */
export type MenuKeys = (event: KeyboardEvent) => boolean

/** Where the content of a tile's menu puts what takes its shortcuts. */
export const MenuKeysContext = createContext<Ref<MenuKeys>>(null)

/** Lets the shortcuts of the menu being rendered act on the focused tile. */
export function useMenuKeys(take: MenuKeys) {
  useImperativeHandle(useContext(MenuKeysContext), () => take)
}
