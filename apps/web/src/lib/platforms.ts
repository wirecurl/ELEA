import type { DevicePlatform } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

/** The systems apps run on: the translated name, and whether a phone or a computer stands for it. */
export const PLATFORMS: Record<DevicePlatform, { label: () => string; phone: boolean }> = {
  ios: { label: m.platform_ios, phone: true },
  android: { label: m.platform_android, phone: true },
  macos: { label: m.platform_macos, phone: false },
  windows: { label: m.platform_windows, phone: false },
  linux: { label: m.platform_linux, phone: false },
}
