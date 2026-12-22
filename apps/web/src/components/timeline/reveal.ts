import { createContext } from 'react'

/** Asks the timeline to bring an asset into view and focus it, such as the last one the viewer showed. */
export interface RevealRequest {
  id: string
}

export const RevealContext = createContext<(request: RevealRequest) => void>(() => undefined)
