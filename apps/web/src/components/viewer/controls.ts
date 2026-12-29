/** How long the controls stay after the last pointer movement or key press. */
export const IDLE_MS = 2500

/**
 * Whether the viewer's controls show, and how they were last asked for: with a pointer that hovers they hide after
 * a while without movement; with touch, a tap shows or hides them and they stay as they are.
 */
export interface Controls {
  shown: boolean
  mode: 'pointer' | 'touch'
}

/** What happened: the pointer moved, a key was pressed, a control took the focus, a touch tapped, or time passed. */
export type ControlsEvent = 'move' | 'key' | 'focus' | 'tap' | 'idle'

export const initialControls = (touch: boolean): Controls => ({ shown: true, mode: touch ? 'touch' : 'pointer' })

/** The controls after an event; `held` says whether the user is at a control, so time passing does not hide them. */
export function nextControls(controls: Controls, event: ControlsEvent, held: boolean): Controls {
  switch (event) {
    case 'move':
      return controls.shown && controls.mode === 'pointer' ? controls : { shown: true, mode: 'pointer' }
    case 'key':
    case 'focus':
      return controls.shown ? controls : { ...controls, shown: true }
    case 'tap':
      return { shown: !controls.shown, mode: 'touch' }
    case 'idle':
      return held || controls.mode === 'touch' || !controls.shown ? controls : { ...controls, shown: false }
  }
}

/** Whether the controls hide once the pointer rests: only when they show and were asked for with a pointer. */
export const hidesWhenIdle = (controls: Controls) => controls.shown && controls.mode === 'pointer'

/** A control the pointer is over or the keyboard is in, one whose menu is open, or one that is there to be used. */
export const HELD_CONTROL =
  '[data-viewer-control]:hover, [data-viewer-control]:has(:focus-visible), [data-viewer-control]:has([aria-expanded="true"]), [data-viewer-control]:has([data-stays])'
