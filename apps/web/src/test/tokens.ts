import css from '@/index.css?raw'

/** The motion tokens of `index.css`, which happy-dom does not load. */
const MOTION = [...css.matchAll(/^\s*(--(?:duration|ease|default-transition)-[\w-]+):\s*([^;]+);/gm)].map(
  ([, name = '', value = '']): [string, string] => [name, value.trim()],
)

/** Puts the motion tokens on the document, as the stylesheet does in a browser; returns how to take them off. */
export function withMotionTokens(): () => void {
  for (const [name, value] of MOTION) document.documentElement.style.setProperty(name, value)
  return () => {
    for (const [name] of MOTION) document.documentElement.style.removeProperty(name)
  }
}
