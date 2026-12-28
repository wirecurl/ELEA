import type { Amount, CurveName, GrainPart, SharpnessPart, VignettePart } from '@/lib/adjustments'
import type { RangeName, ToneName } from '@/lib/color/color'
import { m } from '@/paraglide/messages'

export const AMOUNT_NAMES: Record<Amount, () => string> = {
  exposure: m.edit_exposure,
  contrast: m.edit_contrast,
  highlights: m.edit_highlights,
  shadows: m.edit_shadows,
  whites: m.edit_whites,
  blacks: m.edit_blacks,
  evenLight: m.edit_even_light,
  temperature: m.edit_temperature,
  tint: m.edit_tint,
  vibrance: m.edit_vibrance,
  saturation: m.edit_saturation,
  texture: m.edit_texture,
  clarity: m.edit_clarity,
  dehaze: m.edit_dehaze,
  noise: m.edit_noise,
  colorNoise: m.edit_noise_colour,
}

export const SHARPNESS_NAMES: Record<SharpnessPart, () => string> = {
  amount: m.edit_sharpness,
  radius: m.edit_sharpness_radius,
  protection: m.edit_sharpness_protection,
}

export const VIGNETTE_NAMES: Record<VignettePart, () => string> = {
  amount: m.edit_vignette,
  midpoint: m.edit_vignette_midpoint,
  feather: m.edit_vignette_feather,
  roundness: m.edit_vignette_roundness,
}

export const GRAIN_NAMES: Record<GrainPart, () => string> = {
  amount: m.edit_grain,
  size: m.edit_grain_size,
  roughness: m.edit_grain_roughness,
}

export const CURVE_NAMES: Record<CurveName, () => string> = {
  master: m.edit_curve_master,
  red: m.edit_curve_red,
  green: m.edit_curve_green,
  blue: m.edit_curve_blue,
}

export const RANGE_NAMES: Record<RangeName, () => string> = {
  red: m.edit_range_red,
  orange: m.edit_range_orange,
  yellow: m.edit_range_yellow,
  green: m.edit_range_green,
  aqua: m.edit_range_aqua,
  blue: m.edit_range_blue,
  purple: m.edit_range_purple,
  magenta: m.edit_range_magenta,
}

export const TONE_NAMES: Record<ToneName, () => string> = {
  shadows: m.edit_tone_shadows,
  midtones: m.edit_tone_midtones,
  highlights: m.edit_tone_highlights,
  global: m.edit_tone_global,
}
