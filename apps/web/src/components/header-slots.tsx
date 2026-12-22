import { createContext, useContext } from 'react'

/** Places in the app's header that the page below fills through portals. */
export interface HeaderSlots {
  header: HTMLElement | null
  /** Over the page's title, which steps back while this holds an element with `data-header-title`. */
  title: HTMLElement | null
  /** Before the header's own actions. */
  actions: HTMLElement | null
}

export const HeaderSlotsContext = createContext<HeaderSlots>({ header: null, title: null, actions: null })

export const useHeaderSlots = () => useContext(HeaderSlotsContext)
