import { getLocale } from '@/paraglide/runtime'

/** A date and time from the API, such as "22 Dec 2026, 14:05", in the interface language. */
export const formatDateTime = (iso: string) =>
  new Intl.DateTimeFormat(getLocale(), { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(iso))

/** A date from the API, such as "22 Dec 2026", in the interface language. */
export const formatDate = (iso: string) =>
  new Intl.DateTimeFormat(getLocale(), { dateStyle: 'medium' }).format(new Date(iso))
