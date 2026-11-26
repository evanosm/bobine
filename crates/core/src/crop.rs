//! Recadrage et coins arrondis d'un clip (V4).
//!
//! Le recadrage se fait en fractions de l'image (0 à 1 par côté) : il ne dépend ni de la
//! taille du fichier, ni d'un proxy, ni du format de la séquence. Le calque garde sa taille
//! et sa position : la partie recadrée disparaît simplement.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Crop of a clip image, as fractions of its width or height (0 = nothing removed).
/// `left + right` and `top + bottom` stay below 0.99.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema, Type)]
pub struct Crop {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    /// Rounded corners of the visible part: 0 = square, 1 = as round as possible (half of
    /// its shorter side).
    pub radius: f32,
}

impl Crop {
    pub fn is_none(&self) -> bool {
        *self == Crop::default()
    }
}

/// Changes to a crop. Omitted fields are left unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema, Type)]
pub struct CropPatch {
    pub left: Option<f32>,
    pub top: Option<f32>,
    pub right: Option<f32>,
    pub bottom: Option<f32>,
    pub radius: Option<f32>,
}

impl CropPatch {
    pub fn apply_to(&self, crop: &mut Crop) {
        let set = |target: &mut f32, value: Option<f32>| {
            if let Some(v) = value {
                *target = v;
            }
        };
        set(&mut crop.left, self.left);
        set(&mut crop.top, self.top);
        set(&mut crop.right, self.right);
        set(&mut crop.bottom, self.bottom);
        set(&mut crop.radius, self.radius);
    }
}

/// Bornes du recadrage : chaque côté dans [0, 1), au moins 1 % d'image visible.
pub fn validate_crop(crop: &Crop) -> Result<(), String> {
    let sides = [crop.left, crop.top, crop.right, crop.bottom, crop.radius];
    if !sides
        .iter()
        .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
    {
        return Err("crop values must be between 0 and 1".into());
    }
    if crop.left + crop.right > 0.99 || crop.top + crop.bottom > 0.99 {
        return Err("the crop must leave at least 1 % of the image visible".into());
    }
    Ok(())
}
