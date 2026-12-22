import { onTestFinished, vi } from 'vitest'

import type { PasskeyCreationOptions, PasskeyRequestOptions } from '@/lib/api/schema.gen'

const buffer = (text: string) => new TextEncoder().encode(text).buffer

/** `text` as the base64url the app sends for the bytes of `buffer(text)`. */
export const encoded = (text: string) => btoa(text).replaceAll('+', '-').replaceAll('/', '_').replace(/=+$/, '')

class FakeAttestationResponse {
  readonly clientDataJSON = buffer('client data')
  readonly attestationObject = buffer('attestation object')
}

class FakeAssertionResponse {
  readonly clientDataJSON = buffer('client data')
  readonly authenticatorData = buffer('authenticator data')
  readonly signature = buffer('signature')
  readonly userHandle: ArrayBuffer | null

  constructor(userHandle: string | null) {
    this.userHandle = userHandle === null ? null : buffer(userHandle)
  }
}

class FakePublicKeyCredential {
  static conditional = false

  static isConditionalMediationAvailable() {
    return Promise.resolve(FakePublicKeyCredential.conditional)
  }

  readonly type = 'public-key'
  readonly id: string
  readonly rawId: ArrayBuffer
  readonly response: FakeAttestationResponse | FakeAssertionResponse

  constructor(id: string, response: FakeAttestationResponse | FakeAssertionResponse) {
    this.id = encoded(id)
    this.rawId = buffer(id)
    this.response = response
  }
}

/** A passkey the fake browser just created, with the credential id `id`. */
export const attestation = (id = 'key one') => new FakePublicKeyCredential(id, new FakeAttestationResponse())

/** A passkey's answer to a challenge, from the credential `id` of the user `userHandle`. */
export const assertion = (id = 'key one', userHandle: string | null = 'user handle') =>
  new FakePublicKeyCredential(id, new FakeAssertionResponse(userHandle))

/** The browser's error after the user cancelled its prompt, or after any other `name`. */
export const refusal = (name = 'NotAllowedError') => new DOMException('test refusal', name)

/** Like a browser's autofill, which waits until the page aborts the request. */
const untilAborted = (signal: AbortSignal | null | undefined) =>
  new Promise<never>((_, reject) => {
    signal?.addEventListener('abort', () => reject(refusal('AbortError')))
  })

/**
 * Gives the page a browser with WebAuthn until the test ends. The user cancels every prompt unless the test says
 * otherwise; autofill, when `conditional`, waits until aborted.
 */
export function fakeWebAuthn({ conditional = false } = {}) {
  FakePublicKeyCredential.conditional = conditional
  const create = vi.fn<CredentialsContainer['create']>(() => Promise.reject(refusal()))
  const get = vi.fn<CredentialsContainer['get']>((options) =>
    options?.mediation === 'conditional' ? untilAborted(options.signal) : Promise.reject(refusal()),
  )
  vi.stubGlobal('PublicKeyCredential', FakePublicKeyCredential)
  vi.stubGlobal('AuthenticatorAttestationResponse', FakeAttestationResponse)
  vi.stubGlobal('AuthenticatorAssertionResponse', FakeAssertionResponse)
  Object.defineProperty(navigator, 'credentials', { configurable: true, value: { create, get } })
  onTestFinished(() => {
    Reflect.deleteProperty(navigator, 'credentials')
    vi.unstubAllGlobals()
  })
  return { create, get }
}

export const creationOptions: PasskeyCreationOptions = {
  rp: { id: 'localhost', name: 'Elea' },
  user: { id: encoded('user handle'), name: 'anna', displayName: 'Anna Berg' },
  challenge: encoded('registration challenge'),
  pubKeyCredParams: [{ type: 'public-key', alg: -7 }],
  timeout: 300000,
  excludeCredentials: [{ type: 'public-key', id: encoded('key zero') }],
  authenticatorSelection: { residentKey: 'preferred', requireResidentKey: false, userVerification: 'required' },
  attestation: 'none',
  extensions: { credProps: true, credentialProtectionPolicy: null },
}

export const requestOptions: PasskeyRequestOptions = {
  challenge: encoded('sign-in challenge'),
  rpId: 'localhost',
  timeout: 300000,
  allowCredentials: [],
  userVerification: 'required',
}
