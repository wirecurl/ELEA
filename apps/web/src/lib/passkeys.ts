import { errorMessage } from '@/lib/api/errors'
import type {
  PasskeyAssertion,
  PasskeyAttestation,
  PasskeyCreationOptions,
  PasskeyRequestOptions,
} from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

/** Whether this browser has WebAuthn; it is missing outside secure contexts. */
export function passkeysSupported(): boolean {
  return typeof window.PublicKeyCredential === 'function' && typeof navigator.credentials?.create === 'function'
}

/** Whether the browser can offer passkeys in the autofill of a username field. */
export async function autofillAvailable(): Promise<boolean> {
  if (!passkeysSupported() || !('isConditionalMediationAvailable' in PublicKeyCredential)) return false
  return PublicKeyCredential.isConditionalMediationAvailable()
}

function bytes(base64url: string): Uint8Array<ArrayBuffer> {
  const base64 = base64url.replaceAll('-', '+').replaceAll('_', '/')
  const binary = atob(base64 + '='.repeat((4 - (base64.length % 4)) % 4))
  return Uint8Array.from(binary, (char) => char.charCodeAt(0))
}

function base64url(buffer: ArrayBuffer): string {
  const binary = Array.from(new Uint8Array(buffer), (byte) => String.fromCharCode(byte)).join('')
  return btoa(binary).replaceAll('+', '-').replaceAll('/', '_').replace(/=+$/, '')
}

/** The server's registration options as `navigator.credentials.create()` takes them. */
export function creationOptions(options: PasskeyCreationOptions): PublicKeyCredentialCreationOptions {
  const { extensions } = options
  return {
    rp: options.rp,
    user: { id: bytes(options.user.id), name: options.user.name, displayName: options.user.displayName },
    challenge: bytes(options.challenge),
    pubKeyCredParams: options.pubKeyCredParams,
    timeout: options.timeout ?? undefined,
    excludeCredentials: options.excludeCredentials.map(({ type, id }) => ({ type, id: bytes(id) })),
    authenticatorSelection: options.authenticatorSelection,
    attestation: options.attestation,
    extensions: {
      credProps: extensions.credProps ?? undefined,
      credentialProtectionPolicy: extensions.credentialProtectionPolicy ?? undefined,
      enforceCredentialProtectionPolicy: extensions.enforceCredentialProtectionPolicy ?? undefined,
    },
  }
}

/** The server's sign-in or confirmation options as `navigator.credentials.get()` takes them. */
export function requestOptions(options: PasskeyRequestOptions): PublicKeyCredentialRequestOptions {
  return {
    challenge: bytes(options.challenge),
    rpId: options.rpId,
    timeout: options.timeout ?? undefined,
    allowCredentials: options.allowCredentials.map(({ type, id }) => ({ type, id: bytes(id) })),
    userVerification: options.userVerification,
  }
}

/** The browser handed back something other than a passkey. */
const notAPasskey = () => new DOMException('the browser returned no passkey', 'NotSupportedError')

/** Lets the user create a passkey with the server's options and returns it as the server takes it. */
export async function createPasskey(options: PasskeyCreationOptions): Promise<PasskeyAttestation> {
  const credential = await navigator.credentials.create({ publicKey: creationOptions(options) })
  if (
    !(credential instanceof PublicKeyCredential) ||
    !(credential.response instanceof AuthenticatorAttestationResponse)
  )
    throw notAPasskey()
  return {
    id: base64url(credential.rawId),
    clientDataJSON: base64url(credential.response.clientDataJSON),
    attestationObject: base64url(credential.response.attestationObject),
  }
}

/**
 * Lets the user pick a passkey for the server's challenge and returns its answer as the server takes it. With
 * `conditional` mediation the browser offers the passkeys in the autofill of the username field and waits.
 */
export async function getPasskey(
  options: PasskeyRequestOptions,
  mediation?: 'conditional',
  signal?: AbortSignal,
): Promise<PasskeyAssertion> {
  const credential = await navigator.credentials.get({ publicKey: requestOptions(options), mediation, signal })
  if (!(credential instanceof PublicKeyCredential) || !(credential.response instanceof AuthenticatorAssertionResponse))
    throw notAPasskey()
  const { response } = credential
  return {
    id: base64url(credential.rawId),
    clientDataJSON: base64url(response.clientDataJSON),
    authenticatorData: base64url(response.authenticatorData),
    signature: base64url(response.signature),
    userHandle: response.userHandle === null ? null : base64url(response.userHandle),
  }
}

/** What to tell the user after a passkey failed; nothing when they cancelled it themselves. */
export function passkeyFailure(error: unknown): string | undefined {
  if (!(error instanceof DOMException)) return errorMessage(error)
  switch (error.name) {
    // Cancelling the browser's prompt and letting it time out look the same to the page.
    case 'NotAllowedError':
    case 'AbortError':
      return undefined
    case 'InvalidStateError':
      return m.passkey_error_exists_here()
    case 'SecurityError':
      return m.passkey_error_address()
    default:
      return m.passkey_error_browser()
  }
}

const BROWSERS: [RegExp, string][] = [
  [/\bEdg(e|A|iOS)?\//, 'Edge'],
  [/\b(OPR|Opera)\//, 'Opera'],
  [/\b(Firefox|FxiOS)\//, 'Firefox'],
  [/\b(Chrome|CriOS|Chromium)\//, 'Chrome'],
  [/\bSafari\//, 'Safari'],
]

const SYSTEMS: [RegExp, string][] = [
  [/\b(iPhone|iPad|iPod)\b/, 'iOS'],
  [/\bAndroid\b/, 'Android'],
  [/\bCrOS\b/, 'ChromeOS'],
  [/\bWindows\b/, 'Windows'],
  [/\bMac OS X\b/, 'macOS'],
  [/\bLinux\b/, 'Linux'],
]

const first = (patterns: [RegExp, string][], userAgent: string) =>
  patterns.find(([pattern]) => pattern.test(userAgent))?.[1]

/** A name for a passkey made in the browser with `userAgent`, such as "Firefox on Linux", for the user to change. */
export function defaultPasskeyName(userAgent: string): string {
  const browser = first(BROWSERS, userAgent)
  const system = first(SYSTEMS, userAgent)
  if (browser !== undefined && system !== undefined) return m.passkey_default_name({ browser, system })
  return browser ?? system ?? m.passkey_default_name_unknown()
}
