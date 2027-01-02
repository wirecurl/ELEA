import { cn } from 'cn'
import type { SVGProps } from 'react'

import { PRODUCT_NAME } from '@/lib/product'

const LETTER_E =
  'M28.07 62A25 25 0 0 0 66.73 68.58A6.5 6.5 0 0 1 75.43 78.24A38 38 0 1 1 88 50V56a6 6 0 0 1-6 6ZM25 50H75A25 25 0 0 0 25 50Z'

function Logo({ className, children, ...props }: SVGProps<SVGSVGElement>) {
  return (
    <svg role="img" aria-label={PRODUCT_NAME} className={cn('shrink-0 fill-logo', className)} {...props}>
      <path fillRule="evenodd" d={LETTER_E} />
      <path className="fill-logo-sun" d="M36 50a14 14 0 0 1 28 0Z" />
      {children}
    </svg>
  )
}

/** The letter with the sun on its bar, where there is no room for the whole name. */
export function LogoMark(props: SVGProps<SVGSVGElement>) {
  return <Logo viewBox="12 12 76 76" {...props} />
}

/** The name as drawn letters; the sun stands in the first one. */
export function Wordmark(props: SVGProps<SVGSVGElement>) {
  return (
    <Logo viewBox="12 -12 277 100" {...props}>
      <rect x="100" y="-12" width="13" height="100" rx="6.5" />
      <path transform="translate(113 0)" fillRule="evenodd" d={LETTER_E} />
      <path
        fillRule="evenodd"
        d="M213 50a38 38 0 1 1 76 0a38 38 0 1 1-76 0ZM226 50a25 25 0 1 0 50 0a25 25 0 1 0-50 0Z"
      />
      <rect x="276" y="12" width="13" height="76" rx="6.5" />
    </Logo>
  )
}
