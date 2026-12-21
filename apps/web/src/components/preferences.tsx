import { MonitorIcon, MoonIcon, Settings2Icon, SunIcon } from 'lucide-react'

import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { useTheme } from '@/hooks/use-theme'
import { isTheme } from '@/lib/theme'
import { m } from '@/paraglide/messages'
import { getLocale, isLocale, type Locale, locales, setLocale } from '@/paraglide/runtime'

/** Each language in its own words, so it can be found whatever the current language is. */
const LANGUAGE_NAMES: Record<Locale, string> = { en: 'English', de: 'Deutsch' }

function ThemeRadioGroup() {
  const { theme, setTheme } = useTheme()
  const options = [
    { value: 'system', label: m.theme_system(), icon: MonitorIcon },
    { value: 'light', label: m.theme_light(), icon: SunIcon },
    { value: 'dark', label: m.theme_dark(), icon: MoonIcon },
  ]
  return (
    <DropdownMenuRadioGroup
      value={theme}
      onValueChange={(value) => {
        if (isTheme(value)) setTheme(value)
      }}
    >
      {options.map(({ value, label, icon: Icon }) => (
        <DropdownMenuRadioItem key={value} value={value}>
          <Icon />
          {label}
        </DropdownMenuRadioItem>
      ))}
    </DropdownMenuRadioGroup>
  )
}

function LanguageRadioGroup() {
  const current = getLocale()
  return (
    <DropdownMenuRadioGroup
      value={current}
      onValueChange={(value) => {
        // Paraglide saves the choice and reloads the page in the new language.
        if (isLocale(value) && value !== current) void setLocale(value)
      }}
    >
      {locales.map((locale) => (
        <DropdownMenuRadioItem key={locale} value={locale} lang={locale}>
          {LANGUAGE_NAMES[locale]}
        </DropdownMenuRadioItem>
      ))}
    </DropdownMenuRadioGroup>
  )
}

/** Theme and language as menu groups, for any menu that offers them. */
export function PreferencesGroups() {
  return (
    <>
      <DropdownMenuGroup>
        <DropdownMenuLabel>{m.theme_label()}</DropdownMenuLabel>
        <ThemeRadioGroup />
      </DropdownMenuGroup>
      <DropdownMenuSeparator />
      <DropdownMenuGroup>
        <DropdownMenuLabel>{m.language_label()}</DropdownMenuLabel>
        <LanguageRadioGroup />
      </DropdownMenuGroup>
    </>
  )
}

/** Theme and language for pages shown before sign-in. */
export function PreferencesMenu() {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<Button variant="ghost" size="icon" aria-label={m.preferences_label()} />}>
        <Settings2Icon />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-56">
        <PreferencesGroups />
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
