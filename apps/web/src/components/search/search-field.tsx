import { useMatch, useNavigate } from '@tanstack/react-router'
import { cn } from 'cn'
import { SearchIcon } from 'lucide-react'
import { type FormEvent, type KeyboardEvent, useEffect, useRef, useState } from 'react'

import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input-group'
import { isNarrowed, type SearchOf } from '@/lib/search'
import { m } from '@/paraglide/messages'

/** The header's search field, which `/` and Ctrl+K reach from anywhere. On the search page it holds that search. */
export function SearchField() {
  const search = useMatch({ from: '/_app/search', shouldThrow: false, select: (match) => match.search })
  // A new search from elsewhere, such as the back button, replaces what was typed.
  return <Field key={search?.q ?? ''} search={search} />
}

function Field({ search }: { search: SearchOf | undefined }) {
  const navigate = useNavigate()
  const input = useRef<HTMLInputElement>(null)
  const [text, setText] = useState(search?.q ?? '')

  useEffect(() => {
    const reach = (event: globalThis.KeyboardEvent) => {
      if (event.defaultPrevented || event.altKey || event.shiftKey) return
      const command = (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k'
      const slash = event.key === '/' && !event.ctrlKey && !event.metaKey
      if (!command && !slash) return
      const { target } = event
      // A field keeps its slash, and an open dialog such as the viewer keeps the keyboard.
      if (target instanceof HTMLElement && target.closest('[role="dialog"], [role="alertdialog"]')) return
      if (slash && target instanceof HTMLElement && (target.isContentEditable || target.closest('input, textarea'))) {
        return
      }
      event.preventDefault()
      input.current?.focus()
      input.current?.select()
    }
    window.addEventListener('keydown', reach)
    return () => window.removeEventListener('keydown', reach)
  }, [])

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const q = text.trim() || undefined
    if (q === undefined && !(search && isNarrowed(search))) return
    void navigate({ to: '/search', search: { ...search, q } })
  }

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key !== 'Escape') return
    event.preventDefault()
    if (text) setText('')
    else event.currentTarget.blur()
  }

  return (
    <form
      role="search"
      onSubmit={submit}
      className={cn(
        'w-36 transition-[width] motion-reduce:transition-none sm:w-56 md:w-36 lg:w-72',
        // Phones need the room for the page's title.
        !text && 'max-sm:not-focus-within:w-10',
      )}
    >
      <InputGroup>
        <InputGroupAddon>
          <SearchIcon />
        </InputGroupAddon>
        <InputGroupInput
          ref={input}
          type="search"
          value={text}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={onKeyDown}
          placeholder={m.search_placeholder()}
          aria-label={m.search_label()}
          aria-keyshortcuts="/ Control+K Meta+K"
          maxLength={300}
          enterKeyHint="search"
          className="max-sm:not-focus:placeholder:text-transparent"
        />
        {!text && (
          <InputGroupAddon align="inline-end" className="max-md:hidden">
            <kbd data-slot="kbd">/</kbd>
          </InputGroupAddon>
        )}
      </InputGroup>
    </form>
  )
}
