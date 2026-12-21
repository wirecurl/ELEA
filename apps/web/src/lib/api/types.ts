/**
 * Request and response types of the endpoints the web app uses, with decoders for the responses.
 * Written by hand until they are generated from the server's OpenAPI document.
 */
import { type Decoder, DecodeError } from './client'

export interface ServerInfo {
  version: string
  needsSetup: boolean
}

export interface Me {
  id: string
  username: string
  name: string
  isAdmin: boolean
  personalLibraryId: string
}

export interface Invitation {
  admin: boolean
}

export interface SignInRequest {
  username: string
  password: string
}

export interface AcceptInvitationRequest {
  username: string
  name: string
  password: string
}

function object(value: unknown): object {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) throw new DecodeError('expected an object')
  return value
}

function field(value: object, key: string): unknown {
  return key in value ? Reflect.get(value, key) : undefined
}

function string(value: object, key: string): string {
  const result = field(value, key)
  if (typeof result !== 'string') throw new DecodeError(`${key}: expected a string`)
  return result
}

function boolean(value: object, key: string): boolean {
  const result = field(value, key)
  if (typeof result !== 'boolean') throw new DecodeError(`${key}: expected a boolean`)
  return result
}

export const decodeServerInfo: Decoder<ServerInfo> = (value) => {
  const body = object(value)
  return { version: string(body, 'version'), needsSetup: boolean(body, 'needsSetup') }
}

export const decodeMe: Decoder<Me> = (value) => {
  const body = object(value)
  return {
    id: string(body, 'id'),
    username: string(body, 'username'),
    name: string(body, 'name'),
    isAdmin: boolean(body, 'isAdmin'),
    personalLibraryId: string(body, 'personalLibraryId'),
  }
}

export const decodeInvitation: Decoder<Invitation> = (value) => ({ admin: boolean(object(value), 'admin') })
