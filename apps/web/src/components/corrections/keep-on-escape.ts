import type { BaseUIEvent } from '@base-ui/react/types'
import type { KeyboardEvent } from 'react'

/** Lets Escape close the dialog around a combobox whose list is closed; the combobox itself would drop its value. */
export function keepOnEscape(event: BaseUIEvent<KeyboardEvent<HTMLInputElement>>) {
  if (event.key === 'Escape' && event.currentTarget.getAttribute('aria-expanded') !== 'true') {
    event.preventBaseUIHandler()
  }
}
