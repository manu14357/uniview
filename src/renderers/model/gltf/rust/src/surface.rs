//! Materials as flat colours. glTF states them linearly, the viewer's colours
//! are sRGB.

use uniview_model::DEFAULT_COLOR;

use crate::schema::{AlphaMode, Material};

/// How much a fully transmissive material such as glass lets through.
const GLASS: f32 = 0.7;

#[derive(Debug, Clone, Copy)]
pub struct Surface {
    /// `None` when the file leaves the colour open.
    color: Option<[f32; 4]>,
    see_through: bool,
    pub textured: bool,
}

impl Surface {
    pub fn new(material: Option<&Material>) -> Self {
        let Some(material) = material else {
            return Self { color: None, see_through: false, textured: false };
        };
        let (factor, textured) = match &material.extensions.specular_glossiness {
            Some(old) => {
                let mut factor = old.diffuse_factor.unwrap_or([1.0; 4]);
                // A metal has no diffuse colour; what one sees is its reflection.
                if let (Some(specular), true) = (old.specular_factor, factor[..3].iter().all(|c| *c < 0.01)) {
                    factor[..3].copy_from_slice(&specular);
                }
                (factor, old.diffuse_texture.is_some())
            }
            None => {
                let base = &material.pbr_metallic_roughness;
                (base.base_color_factor.unwrap_or([1.0; 4]), base.base_color_texture.is_some())
            }
        };
        let [r, g, b, mut a] = factor;
        let blend = material.alpha_mode == AlphaMode::Blend;
        if !blend {
            a = 1.0;
        }
        let passes = material.extensions.transmission.as_ref().map_or(0.0, |t| t.transmission_factor.clamp(0.0, 1.0));
        a *= 1.0 - GLASS * passes;
        // White under a texture only says "as the texture is".
        let open = textured && a >= 1.0 && [r, g, b].iter().all(|c| *c >= 0.99);
        Self { color: (!open).then_some([r, g, b, a]), see_through: blend || passes > 0.0, textured }
    }

    /// The colour of a primitive without colours per vertex.
    pub fn flat(&self) -> [u8; 4] {
        self.color.map_or(DEFAULT_COLOR, |[r, g, b, a]| {
            let [r, g, b] = [r, g, b].map(|c| (encode(c.clamp(0.0, 1.0)) * 255.0).round() as u8);
            [r, g, b, opacity(a)]
        })
    }

    /// Colours per vertex multiply that of the material.
    pub fn tint(&self, vertices: &[[f32; 4]]) -> Vec<[u8; 4]> {
        const STEPS: usize = 4096;
        let table: Vec<u8> = (0..=STEPS).map(|i| (encode(i as f32 / STEPS as f32) * 255.0).round() as u8).collect();
        let factor = self.color.unwrap_or([1.0; 4]);
        let channel = |v: f32| table[(v.clamp(0.0, 1.0) * STEPS as f32 + 0.5) as usize];
        vertices
            .iter()
            .map(|v| {
                let a = if self.see_through { opacity(factor[3] * v[3]) } else { 255 };
                [channel(factor[0] * v[0]), channel(factor[1] * v[1]), channel(factor[2] * v[2]), a]
            })
            .collect()
    }
}

/// Alpha 0 means "no colour" to the viewer.
fn opacity(a: f32) -> u8 {
    ((a.clamp(0.0, 1.0) * 255.0).round() as u8).max(1)
}

fn encode(linear: f32) -> f32 {
    if linear <= 0.003_130_8 { linear * 12.92 } else { 1.055 * linear.powf(1.0 / 2.4) - 0.055 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_linear_colours_into_srgb() {
        let surface = Surface { color: Some([0.5, 0.0, 1.0, 1.0]), see_through: false, textured: false };
        assert_eq!(surface.flat(), [188, 0, 255, 255]);
        assert_eq!(surface.tint(&[[0.5, 1.0, 0.2, 0.3]]), [[137, 0, 124, 255]]);
    }
}
