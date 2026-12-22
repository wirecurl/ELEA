import { useSuspenseQuery } from '@tanstack/react-query'
import { CircleAlertIcon, KeyRoundIcon } from 'lucide-react'
import { useEffect, useEffectEvent, useRef, useState } from 'react'

import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { FieldSeparator } from '@/components/ui/field'
import { Spinner } from '@/components/ui/spinner'
import { serverInfoQuery, signInWithPasskey, startPasskeySignIn } from '@/lib/api/endpoints'
import type { PasskeyAssertion } from '@/lib/api/schema.gen'
import { autofillAvailable, getPasskey, passkeyFailure, passkeysSupported } from '@/lib/passkeys'
import { m } from '@/paraglide/messages'

/** The server's challenges last five minutes; autofill waits longer, so it takes a fresh one before that. */
const AUTOFILL_REFRESH_MS = 4 * 60 * 1000

interface Picked {
  challengeId: string
  credential: PasskeyAssertion
}

/**
 * Offers the user's passkeys in the autofill of the username field, whose `autocomplete` must name `webauthn`,
 * until one is picked or `signal` aborts.
 */
async function pickFromAutofill(signal: AbortSignal): Promise<Picked | undefined> {
  if (!(await autofillAvailable())) return undefined
  while (!signal.aborted) {
    const { challengeId, options } = await startPasskeySignIn(signal)
    const round = new AbortController()
    const stop = () => round.abort()
    const timer = setTimeout(stop, AUTOFILL_REFRESH_MS)
    signal.addEventListener('abort', stop)
    try {
      return { challengeId, credential: await getPasskey(options, 'conditional', round.signal) }
    } catch (error) {
      if (!round.signal.aborted) throw error
    } finally {
      clearTimeout(timer)
      signal.removeEventListener('abort', stop)
    }
  }
  return undefined
}

/** Signing in with a passkey, by button or from the username field's autofill, when the server offers passkeys. */
export function PasskeySignIn({ onSignedIn }: { onSignedIn: () => Promise<void> }) {
  const { data: server } = useSuspenseQuery(serverInfoQuery)
  return server.passkeys && passkeysSupported() ? <PasskeyButton onSignedIn={onSignedIn} /> : null
}

function PasskeyButton({ onSignedIn }: { onSignedIn: () => Promise<void> }) {
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<string>()
  // Bumped to offer autofill again after it ended or gave way to the button.
  const [offer, setOffer] = useState(0)
  const autofill = useRef<AbortController>(undefined)

  const finish = async ({ challengeId, credential }: Picked) => {
    setPending(true)
    try {
      await signInWithPasskey({ challengeId, credential })
      await onSignedIn()
    } finally {
      setPending(false)
    }
  }
  const finishPicked = useEffectEvent(finish)

  useEffect(() => {
    const controller = new AbortController()
    autofill.current = controller
    // Only a passkey the user picked brings autofill back, so a failing start cannot repeat itself; the button
    // still reports why.
    pickFromAutofill(controller.signal)
      .then(async (picked) => {
        if (picked === undefined) return
        try {
          await finishPicked(picked)
        } catch (failure) {
          setError(passkeyFailure(failure))
          setOffer((count) => count + 1)
        }
      })
      .catch(() => undefined)
    return () => controller.abort()
  }, [offer])

  const signIn = async () => {
    // A browser runs one passkey request at a time, so the waiting autofill gives way.
    autofill.current?.abort()
    setError(undefined)
    setPending(true)
    try {
      const { challengeId, options } = await startPasskeySignIn()
      await finish({ challengeId, credential: await getPasskey(options) })
    } catch (failure) {
      setError(passkeyFailure(failure))
      setOffer((count) => count + 1)
    } finally {
      setPending(false)
    }
  }

  return (
    <>
      <FieldSeparator className="*:data-[slot=field-separator-content]:bg-card">{m.sign_in_or()}</FieldSeparator>
      {error !== undefined && (
        <Alert variant="destructive">
          <CircleAlertIcon />
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      )}
      <Button type="button" variant="outline" size="lg" disabled={pending} onClick={() => void signIn()}>
        {pending ? <Spinner data-icon="inline-start" /> : <KeyRoundIcon data-icon="inline-start" />}
        {m.sign_in_passkey()}
      </Button>
    </>
  )
}
