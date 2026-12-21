import 'react'

declare module 'react' {
  /** Allows CSS custom properties in `style` without a cast. */
  interface CSSProperties {
    [name: `--${string}`]: string | number | undefined
  }
}
