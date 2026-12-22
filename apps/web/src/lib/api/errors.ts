import { m } from '@/paraglide/messages'

import { ApiError, INVALID_RESPONSE, NETWORK_ERROR } from './client'

const messages = new Map<string, () => string>([
  [NETWORK_ERROR, m.error_network],
  [INVALID_RESPONSE, m.error_invalid_response],
  ['unauthenticated', m.error_unauthenticated],
  ['invalid_credentials', m.error_invalid_credentials],
  ['too_many_attempts', m.error_too_many_attempts],
  ['invitation_not_found', m.error_invitation_not_found],
  ['invitation_expired', m.error_invitation_expired],
  ['invitation_used', m.error_invitation_used],
  ['username_taken', m.error_username_taken],
  ['internal', m.error_internal],
  ['invalid_request', m.error_invalid_request],
  ['forbidden', m.error_forbidden],
  ['origin_not_allowed', m.error_origin_not_allowed],
  ['invalid_username', m.error_invalid_username],
  ['invalid_name', m.error_invalid_name],
  ['invalid_password', m.error_invalid_password],
  ['wrong_password', m.error_wrong_password],
  ['invalid_expiry', m.error_invalid_expiry],
  ['public_url_missing', m.error_public_url_missing],
  ['user_not_found', m.error_user_not_found],
  ['last_admin', m.error_last_admin],
  ['device_not_found', m.error_device_not_found],
  ['invalid_trash_days', m.error_invalid_trash_days],
  ['asset_not_found', m.error_asset_not_found],
  ['not_ready', m.error_not_ready],
  ['rendition_unavailable', m.error_rendition_unavailable],
  ['invalid_library_name', m.error_invalid_library_name],
  ['shared_library_exists', m.error_shared_library_exists],
  ['shared_library_not_found', m.error_shared_library_not_found],
  ['not_a_member', m.error_not_a_member],
  ['already_member', m.error_already_member],
  ['already_invited', m.error_already_invited],
  ['library_invitation_not_found', m.error_library_invitation_not_found],
  ['invalid_contribution_rules', m.error_invalid_contribution_rules],
  ['move_forbidden', m.error_move_forbidden],
  ['resource_not_found', m.error_resource_not_found],
  ['invalid_immich_address', m.error_invalid_immich_address],
  ['invalid_immich_key', m.error_invalid_immich_key],
  ['immich_address_blocked', m.error_immich_address_blocked],
  ['immich_key_rejected', m.error_immich_key_rejected],
  ['immich_unsupported', m.error_immich_unsupported],
  ['immich_unreachable', m.error_immich_unreachable],
  ['immich_source_exists', m.error_immich_source_exists],
  ['immich_source_not_found', m.error_immich_source_not_found],
  ['immich_account_changed', m.error_immich_account_changed],
  ['invalid_upload_header', m.error_invalid_upload_header],
  ['invalid_asset_key', m.error_invalid_asset_key],
  ['asset_key_required', m.error_asset_key_required],
  ['role_mismatch', m.error_role_mismatch],
  ['payload_too_large', m.error_payload_too_large],
  ['unsupported_media', m.error_unsupported_media],
  ['unsupported_media_type', m.error_unsupported_media_type],
])

/** The translated text for an error; the one place that maps API error codes to words. */
export function errorMessage(error: unknown): string {
  const message = error instanceof ApiError ? messages.get(error.code) : undefined
  return (message ?? m.error_unexpected)()
}
