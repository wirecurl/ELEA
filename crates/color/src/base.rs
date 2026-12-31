//! What an edit starts from, the camera's picture or the light on its sensor, and what that means for its temperatures.
//!
//! On the light they reach further, see [`Base::acting`]. Those of looks and presets are always the ones of a picture, so
//! that they do the same to every photo.

use elea_protocol::{Adjustments, EditStyle, MAX_AMOUNT, Mask, PhotoEdit};

use crate::raw::Relight;

/// Up to which temperature the light of the sensor changes as a picture does.
const FINE: f64 = 25.0;
/// What the highest temperature is on the scale of a picture.
const FURTHEST: f64 = 180.0;

/// What the white balance of an edit works on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Base {
    #[default]
    Picture,
    /// The light of the sensor. Up to 25 the temperature is the one of a picture, and its ends reach beyond the step from
    /// daylight to a light bulb.
    Light,
}

impl Base {
    /// What `edit` starts from.
    #[must_use]
    pub fn of(edit: &PhotoEdit) -> Self {
        if edit.raw.is_some_and(|process| process != 0) { Self::Light } else { Self::Picture }
    }

    /// The highest temperature there is, on the scale of a picture.
    #[must_use]
    pub fn furthest(self) -> f64 {
        match self {
            Self::Picture => MAX_AMOUNT,
            Self::Light => FURTHEST,
        }
    }

    /// The settings with the temperature that they have on a picture.
    #[must_use]
    pub fn acting(self, settings: &Adjustments) -> Adjustments {
        let temperature = settings.temperature;
        let temperature = match self {
            Self::Picture => temperature,
            Self::Light => {
                let beyond = (temperature.abs() - FINE).max(0.0) / (MAX_AMOUNT - FINE);
                temperature + (FURTHEST - MAX_AMOUNT) * beyond * beyond * temperature.signum()
            }
        };
        Adjustments { temperature, ..settings.clone() }
    }

    /// Where the slider has to be for a `temperature` as it is on a picture: the way back from [`Self::acting`].
    #[must_use]
    pub fn slider(self, temperature: f64) -> f64 {
        let over = temperature.abs() - FINE;
        if self == Self::Picture || over <= 0.0 {
            return temperature;
        }
        // `over` is `far` steps and a part of their square.
        let (far, more) = (MAX_AMOUNT - FINE, FURTHEST - MAX_AMOUNT);
        let beyond = 2.0 * over / (far + (far * far + 4.0 * more * over).sqrt());
        (FINE + far * beyond) * temperature.signum()
    }

    /// What a photo that starts from this, with these `masks`, does once it has all light and colour of one that starts from
    /// `other`. It stays with what it has; but one that has asked for no other light so far, or only for some that goes now,
    /// does as the other one, if it `has_light`.
    pub fn after_copy<E>(
        self,
        other: Self,
        masks: &[Mask],
        has_light: impl FnOnce() -> Result<bool, E>,
    ) -> Result<Self, E> {
        let stays = self == other || self == Self::Light || asks_for_light(&Adjustments::default(), None, masks);
        Ok(if stays || !has_light()? { self } else { Self::Light })
    }

    /// A look or preset as it is laid on a photo that starts from this.
    #[must_use]
    pub fn laid(self, style: &Adjustments) -> Adjustments {
        Adjustments { temperature: self.slider(style.temperature), ..style.clone() }
    }

    /// Changes the temperatures of an edit that starts from this to those that do the same on `to`. A picture has no more
    /// than 100 of them, so a light bulb may keep some of its warmth there. The style leads to the light and colour as it
    /// did.
    pub fn carry(self, to: Self, settings: &mut Adjustments, style: Option<&mut EditStyle>, masks: &mut [Mask]) {
        if self == to {
            return;
        }
        let carried =
            |settings: &Adjustments| to.slider(self.acting(settings).temperature).clamp(-MAX_AMOUNT, MAX_AMOUNT);
        let now = carried(settings);
        for mask in masks {
            // They add to that of the photo.
            let there = carried(&mask.adjustments.on(settings));
            if mask.adjustments.temperature != 0.0 {
                mask.adjustments.temperature = (there - now).clamp(-MAX_AMOUNT, MAX_AMOUNT);
            }
        }
        settings.temperature = now;
        if let Some(style) = style {
            let part = (style.strength / 100.0).clamp(0.0, 1.0);
            let [mut own, mut fitted] = [&style.own, &style.fitted].map(carried);
            // The scales bend, so what lies between the two moves another way than they do. The nearer one gives way, and
            // the other one only where that comes to an end.
            let mut lead = |far: bool| {
                let (end, other, part) = if far { (&mut fitted, own, part) } else { (&mut own, fitted, 1.0 - part) };
                if part > 0.0 {
                    *end = (other + (now - other) / part).clamp(-MAX_AMOUNT, MAX_AMOUNT);
                }
            };
            lead(part >= 0.5);
            lead(part < 0.5);
            (style.own.temperature, style.fitted.temperature) = (own, fitted);
        }
    }
}

/// Whether light and colour or the `masks` ask for other light than that of the picture, be it only once the style in
/// them gets stronger or goes.
#[must_use]
pub fn asks_for_light(adjustments: &Adjustments, style: Option<&EditStyle>, masks: &[Mask]) -> bool {
    let asks = |settings| Relight::is_asked_for(settings, masks);
    asks(adjustments) || style.is_some_and(|style| asks(&style.own) || asks(&style.fitted))
}

/// Has an edit start from the camera's picture from now on, looking as it did as far as that can.
pub fn leave_light(edit: &mut PhotoEdit, style: Option<&mut EditStyle>) {
    let from = Base::of(edit);
    from.carry(Base::Picture, &mut edit.adjustments, style, edit.masks.as_deref_mut().unwrap_or_default());
    edit.raw = None;
}
