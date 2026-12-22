import { describe, expect, it } from 'vitest'

import { ApiError } from '@/lib/api/client'
import type { PasskeyDescriptor } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import {
  assertion,
  attestation,
  creationOptions as serverCreationOptions,
  encoded,
  fakeWebAuthn,
  refusal,
  requestOptions as serverRequestOptions,
} from '@/test/webauthn'

import {
  autofillAvailable,
  createPasskey,
  creationOptions,
  defaultPasskeyName,
  getPasskey,
  passkeyFailure,
  passkeysSupported,
  requestOptions,
} from './passkeys'

const text = (source: BufferSource | undefined) =>
  source instanceof Uint8Array ? new TextDecoder().decode(source) : `not bytes: ${String(source)}`

describe('support', () => {
  it('is missing without WebAuthn, as outside a secure context', async () => {
    expect(passkeysSupported()).toBe(false)
    expect(await autofillAvailable()).toBe(false)
  })

  it('is there with WebAuthn, and autofill only where the browser offers it', async () => {
    fakeWebAuthn()
    expect(passkeysSupported()).toBe(true)
    expect(await autofillAvailable()).toBe(false)
  })

  it('knows when the browser offers passkeys in autofill', async () => {
    fakeWebAuthn({ conditional: true })
    expect(await autofillAvailable()).toBe(true)
  })
})

describe('options', () => {
  it('turns the server’s registration options into bytes where the browser wants them', () => {
    const options = creationOptions(serverCreationOptions)

    expect(text(options.challenge)).toBe('registration challenge')
    expect(text(options.user.id)).toBe('user handle')
    expect(options.user).toMatchObject({ name: 'anna', displayName: 'Anna Berg' })
    expect(options.excludeCredentials?.map(({ type, id }) => [type, text(id)])).toEqual([['public-key', 'key zero']])
    expect(options.authenticatorSelection).toEqual({
      residentKey: 'preferred',
      requireResidentKey: false,
      userVerification: 'required',
    })
    expect(options.rp).toEqual({ id: 'localhost', name: 'Elea' })
    expect(options.extensions).toEqual({
      credProps: true,
      credentialProtectionPolicy: undefined,
      enforceCredentialProtectionPolicy: undefined,
    })
  })

  it('turns the server’s sign-in options into what the browser takes', () => {
    const options = requestOptions({ ...serverRequestOptions, timeout: null })

    expect(text(options.challenge)).toBe('sign-in challenge')
    expect(options).toMatchObject({ rpId: 'localhost', userVerification: 'required', timeout: undefined })
  })

  it('allows only the passkeys the server names', () => {
    const allowCredentials: PasskeyDescriptor[] = [{ type: 'public-key', id: encoded('key one') }]

    const options = requestOptions({ ...serverRequestOptions, allowCredentials })

    expect(options.allowCredentials?.map(({ type, id }) => [type, text(id)])).toEqual([['public-key', 'key one']])
    expect(requestOptions(serverRequestOptions).allowCredentials).toEqual([])
  })

  it.each([
    ['that lacks two padding characters', 'a', 'YQ'],
    ['that lacks one padding character', 'ab', 'YWI'],
    ['with the URL-safe letters', 'ûÿþ', '-__-'],
  ])('decodes base64url %s', (_, bytes, base64url) => {
    const decoded = creationOptions({ ...serverCreationOptions, challenge: base64url }).challenge
    expect(decoded instanceof Uint8Array ? Array.from(decoded) : decoded).toEqual(
      Array.from(bytes, (char) => char.charCodeAt(0)),
    )
  })
})

describe('creating a passkey', () => {
  it('hands the browser the options and the server the encoded answer', async () => {
    const { create } = fakeWebAuthn()
    create.mockResolvedValueOnce(attestation('key one'))

    expect(await createPasskey(serverCreationOptions)).toEqual({
      id: encoded('key one'),
      clientDataJSON: encoded('client data'),
      attestationObject: encoded('attestation object'),
    })
    expect(text(create.mock.calls[0]?.[0]?.publicKey?.challenge)).toBe('registration challenge')
  })

  it('refuses what is not a new passkey', async () => {
    const { create } = fakeWebAuthn()
    create.mockResolvedValueOnce(null)
    await expect(createPasskey(serverCreationOptions)).rejects.toMatchObject({ name: 'NotSupportedError' })

    create.mockResolvedValueOnce(assertion())
    await expect(createPasskey(serverCreationOptions)).rejects.toMatchObject({ name: 'NotSupportedError' })
  })

  it('passes on the browser’s refusal', async () => {
    fakeWebAuthn()
    await expect(createPasskey(serverCreationOptions)).rejects.toMatchObject({ name: 'NotAllowedError' })
  })
})

describe('using a passkey', () => {
  it('hands the server the encoded answer with its user handle', async () => {
    const { get } = fakeWebAuthn()
    get.mockResolvedValueOnce(assertion('key one', 'user handle'))

    expect(await getPasskey(serverRequestOptions)).toEqual({
      id: encoded('key one'),
      clientDataJSON: encoded('client data'),
      authenticatorData: encoded('authenticator data'),
      signature: encoded('signature'),
      userHandle: encoded('user handle'),
    })
    expect(get.mock.calls[0]?.[0]).toMatchObject({ mediation: undefined, signal: undefined })
  })

  it('sends no user handle when the authenticator gave none', async () => {
    const { get } = fakeWebAuthn()
    get.mockResolvedValueOnce(assertion('key one', null))

    expect((await getPasskey(serverRequestOptions)).userHandle).toBeNull()
  })

  it('waits in autofill until aborted', async () => {
    const { get } = fakeWebAuthn({ conditional: true })
    const controller = new AbortController()
    const waiting = getPasskey(serverRequestOptions, 'conditional', controller.signal)
    controller.abort()

    await expect(waiting).rejects.toMatchObject({ name: 'AbortError' })
    expect(get.mock.calls[0]?.[0]).toMatchObject({ mediation: 'conditional', signal: controller.signal })
  })

  it('refuses what is not a passkey’s answer', async () => {
    const { get } = fakeWebAuthn()
    get.mockResolvedValueOnce(attestation())
    await expect(getPasskey(serverRequestOptions)).rejects.toMatchObject({ name: 'NotSupportedError' })
  })
})

describe('failures', () => {
  it.each(['NotAllowedError', 'AbortError'])('stays quiet when the user cancelled (%s)', (name) => {
    expect(passkeyFailure(refusal(name))).toBeUndefined()
  })

  it.each([
    ['InvalidStateError', m.passkey_error_exists_here],
    ['SecurityError', m.passkey_error_address],
    ['NotSupportedError', m.passkey_error_browser],
    ['UnknownError', m.passkey_error_browser],
  ])('explains %s', (name, message) => {
    expect(passkeyFailure(refusal(name))).toBe(message())
  })

  it('explains the server’s answer', () => {
    expect(passkeyFailure(new ApiError(401, 'passkey_rejected', 'test'))).toBe(m.error_passkey_rejected())
  })
})

describe('default names', () => {
  it.each([
    [
      'Mozilla/5.0 (X11; Linux x86_64; rv:146.0) Gecko/20100101 Firefox/146.0',
      m.passkey_default_name({ browser: 'Firefox', system: 'Linux' }),
    ],
    [
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0',
      m.passkey_default_name({ browser: 'Edge', system: 'Windows' }),
    ],
    [
      'Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Mobile/15E148 Safari/604.1',
      m.passkey_default_name({ browser: 'Safari', system: 'iOS' }),
    ],
    [
      'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36',
      m.passkey_default_name({ browser: 'Chrome', system: 'macOS' }),
    ],
    [
      'Mozilla/5.0 (Linux; Android 15) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36',
      m.passkey_default_name({ browser: 'Chrome', system: 'Android' }),
    ],
    ['SomeBrowser/1.0 (Windows NT 10.0)', 'Windows'],
    ['curl/8.0', m.passkey_default_name_unknown()],
  ])('names a passkey made in %s', (userAgent, name) => {
    expect(defaultPasskeyName(userAgent)).toBe(name)
  })
})
