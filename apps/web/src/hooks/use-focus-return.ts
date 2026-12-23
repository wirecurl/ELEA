import { type FocusEvent, type RefObject, useRef } from 'react'

/**
 * Handlers for a `popup` that takes keys itself: once a dialog or menu over it closes, the focus goes back to where it
 * was, the popup included. Base UI would give it to the first button in it, which shows its tooltip and takes Enter.
 */
export function useFocusReturn(popup: RefObject<HTMLElement | null>) {
  const left = useRef<Element>(undefined)
  return {
    onBlur: ({ currentTarget, target, relatedTarget }: FocusEvent) => {
      if (currentTarget.contains(target) && !currentTarget.contains(relatedTarget)) left.current = target
    },
    onFocus: ({ currentTarget, target, relatedTarget }: FocusEvent) => {
      if (!currentTarget.contains(target) || currentTarget.contains(relatedTarget)) return
      if (left.current === popup.current) popup.current?.focus()
      left.current = undefined
    },
  }
}
