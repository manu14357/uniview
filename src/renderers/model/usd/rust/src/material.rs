//! Materials as flat colours. USD states them linearly, the viewer's colours
//! are sRGB.

use std::collections::HashMap;

use crate::layer::Field;
use crate::stage::Stage;

/// How much a fully transmissive material such as glass lets through.
const GLASS: f64 = 0.7;
/// Shaders that lead to others.
const LONGEST: usize = 16;

/// Outputs of a material, in the order they are tried.
const SURFACES: [&str; 6] =
    ["outputs:surface", "outputs:mtlx:surface", "outputs:mdl:surface", "outputs:ri:surface", "outputs:arnold:surface", "outputs:unreal:surface"];
/// Names for the main colour: of USD's own shader, MaterialX, MDL and others.
const COLORS: [&str; 9] = [
    "inputs:diffuseColor",
    "inputs:base_color",
    "inputs:diffuse_color_constant",
    "inputs:baseColor",
    "inputs:glass_color",
    "inputs:diffuse_reflection_color",
    "inputs:diffuse_color",
    "inputs:color",
    "inputs:Base_Color",
];
/// Inputs that name a picture instead of a colour.
const PICTURES: [&str; 3] = ["inputs:diffuse_texture", "inputs:albedo_texture", "inputs:BaseColor_Tex"];

/// What a material looks like without its textures.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Look {
    /// `None` when the file leaves the colour open, or to the mesh.
    pub color: Option<[f64; 3]>,
    pub opacity: f64,
    pub textured: bool,
}

/// What feeds an input of a shader.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Source {
    Color([f64; 3]),
    Texture,
    /// The colours of the mesh itself.
    Mesh,
}

#[derive(Default)]
pub struct Looks(HashMap<String, Look>);

impl Looks {
    /// The look of the material at a path. `None` without such a material.
    pub fn of(&mut self, stage: &mut Stage, path: &str) -> Option<Look> {
        if let Some(look) = self.0.get(path) {
            return Some(*look);
        }
        let material = stage.prim_at(path)?;
        let look = look(stage, material);
        self.0.insert(path.to_owned(), look);
        Some(look)
    }
}

fn look(stage: &mut Stage, material: u32) -> Look {
    for output in SURFACES {
        let Some(shader) = shader(stage, material, output, 0) else {
            continue;
        };
        if let Some((color, textured)) = color(stage, shader) {
            return Look { color, opacity: opacity(stage, shader), textured };
        }
    }
    Look { opacity: 1.0, ..Look::default() }
}

/// A connection taken apart: the prim it leads to, and which property.
fn follow(stage: &mut Stage, prim: u32, name: &str) -> Option<(u32, String)> {
    let path = stage.paths(prim, name, Field::Connections).into_iter().next()?;
    let (prim, property) = path.rsplit_once('.')?;
    Some((stage.prim_at(prim)?, property.to_owned()))
}

/// The shader behind an output of a material or of a group of shaders.
fn shader(stage: &mut Stage, prim: u32, output: &str, depth: usize) -> Option<u32> {
    let (next, property) = follow(stage, prim, output).filter(|_| depth < LONGEST)?;
    if stage.type_name(next) == "Shader" { Some(next) } else { shader(stage, next, &property, depth + 1) }
}

fn source(stage: &mut Stage, prim: u32, name: &str, depth: usize) -> Option<Source> {
    let linked = follow(stage, prim, name).filter(|_| depth < LONGEST);
    let Some((next, property)) = linked else {
        let numbers = stage.value(prim, name)?.numbers()?;
        let v = numbers.values;
        return Some(Source::Color(if numbers.count < 3 { [v[0]; 3] } else { [v[0], v[1], v[2]] }));
    };
    if property.starts_with("inputs:") || stage.type_name(next) != "Shader" {
        // Asking a group of shaders for a property without a link ends at its value.
        return if (next, &*property) == (prim, name) { None } else { source(stage, next, &property, depth + 1) };
    }
    let id = stage.value(next, "info:id").and_then(|v| v.word()).unwrap_or_default();
    if id.starts_with("UsdPrimvarReader") || id.starts_with("ND_geom") {
        let names = ["inputs:varname", "inputs:geomprop"];
        let reads = |name: &&str| stage.value(next, name).and_then(|v| v.word()).is_some_and(|w| w == "displayColor" || w == "displayOpacity");
        return Some(if names.iter().any(reads) || id.contains("geomcolor") { Source::Mesh } else { Source::Texture });
    }
    if id.starts_with("ND_constant") {
        return source(stage, next, "inputs:value", depth + 1);
    }
    Some(Source::Texture)
}

/// The main colour of a shader and whether a texture has it instead. `None` if
/// it is no surface with a known colour.
fn color(stage: &mut Stage, shader: u32) -> Option<(Option<[f64; 3]>, bool)> {
    for name in PICTURES {
        if stage.value(shader, name).and_then(|v| v.word()).is_some_and(|w| !w.is_empty()) {
            return Some((None, true));
        }
    }
    let found = COLORS.iter().find_map(|name| source(stage, shader, name, 0));
    let id = stage.value(shader, "info:id").and_then(|v| v.word()).unwrap_or_default();
    let preview = id == "UsdPreviewSurface";
    let mut color = match found {
        Some(Source::Color(color)) => color,
        Some(Source::Texture) => return Some((None, true)),
        Some(Source::Mesh) => return Some((None, false)),
        None if preview => [0.18; 3],
        // The other shaders start out almost white.
        None if id.contains("surface") || id.contains("pbr") => [0.8; 3],
        None => return None,
    };
    if let Some(Source::Color([weight, ..])) = ["inputs:base", "inputs:base_weight"].iter().find_map(|n| source(stage, shader, n, 0)) {
        color = color.map(|c| c * weight);
    }
    // A metal may have no colour of its own, and a lamp only its light: what
    // one sees is the reflection or the light.
    if color.iter().all(|c| *c < 0.01) {
        for other in ["inputs:specularColor", "inputs:emissiveColor", "inputs:specular_color", "inputs:emission_color"] {
            if let Some(Source::Color(other)) = source(stage, shader, other, 0) {
                if other.iter().any(|c| *c > 0.05) && (preview || color_is_lit(stage, shader)) {
                    color = other;
                    break;
                }
            }
        }
    }
    Some((Some(color), false))
}

/// Whether a shader of MaterialX gives light at all.
fn color_is_lit(stage: &mut Stage, shader: u32) -> bool {
    let weight = ["inputs:emission", "inputs:emission_luminance"].iter().find_map(|n| source(stage, shader, n, 0));
    matches!(weight, Some(Source::Color([weight, ..])) if weight > 0.0)
}

fn opacity(stage: &mut Stage, shader: u32) -> f64 {
    let mut number = |name: &str| match source(stage, shader, name, 0) {
        Some(Source::Color([r, g, b])) => Some((r + g + b) / 3.0),
        _ => None,
    };
    let solid = ["inputs:opacity", "inputs:geometry_opacity", "inputs:alpha"].iter().find_map(|n| number(n)).unwrap_or(1.0);
    // Cut out where the texture says, and not see-through.
    let solid = if number("inputs:opacityThreshold").is_some_and(|t| t > 0.0) { 1.0 } else { solid };
    let passes = ["inputs:transmission", "inputs:transmission_weight"].iter().find_map(|n| number(n)).unwrap_or(0.0);
    let glass = number("inputs:glass_ior").is_some() || stage_names_glass(stage, shader);
    let passes = if glass { 1.0 } else { passes.clamp(0.0, 1.0) };
    (solid * (1.0 - GLASS * passes)).clamp(0.0, 1.0)
}

fn stage_names_glass(stage: &Stage, shader: u32) -> bool {
    stage.value(shader, "info:mdl:sourceAsset:subIdentifier").and_then(|v| v.word()).is_some_and(|name| name.contains("Glass"))
}

/// A colour for the viewer.
pub fn encoded([r, g, b]: [f64; 3], opacity: f64) -> [u8; 4] {
    let channel = |linear: f64| {
        let c = linear.clamp(0.0, 1.0);
        let c = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (c * 255.0).round() as u8
    };
    // Opacity 0 means "no colour" to the viewer.
    [channel(r), channel(g), channel(b), ((opacity.clamp(0.0, 1.0) * 255.0).round() as u8).max(1)]
}

/// The material that a prim asks for, for itself and all below it.
#[derive(Debug, Clone, Default)]
pub struct Binding {
    material: Option<String>,
    /// Holds over what the prims below ask for.
    strong: bool,
    /// Materials for lists of prims: those and all below them.
    lists: Vec<(Vec<String>, String)>,
}

impl Binding {
    pub fn material(&self) -> Option<&str> {
        self.material.as_deref()
    }

    /// The binding of a prim that is in one of the lists.
    pub fn listed(&self, stage: &Stage, prim: u32) -> Option<Self> {
        if self.lists.is_empty() {
            return None;
        }
        let path = stage.path(prim);
        let holds = |above: &String| path.strip_prefix(above.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
        let (_, material) = self.lists.iter().find(|(prims, _)| prims.iter().any(holds))?;
        Some(Self { material: Some(material.clone()), ..self.clone() })
    }

    /// The binding of a prim below one that has this.
    pub fn below(&self, stage: &mut Stage, prim: u32) -> Self {
        let names = stage.property_names(prim, "material:binding");
        let mut result = self.clone();
        for name in names.iter().filter(|name| name.starts_with("material:binding:collection:")) {
            let [collection, material] = &stage.paths(prim, name, Field::Targets)[..] else {
                continue;
            };
            let Some((owner, collection)) = collection.rsplit_once('.') else {
                continue;
            };
            let Some(owner) = stage.prim_at(owner) else {
                continue;
            };
            let prims = stage.paths(owner, &format!("{collection}:includes"), Field::Targets);
            result.lists.push((prims, material.clone()));
        }
        if let Some(listed) = result.listed(stage, prim) {
            return listed;
        }
        if self.strong {
            return result;
        }
        for name in ["material:binding:preview", "material:binding", "material:binding:full"] {
            if !names.iter().any(|n| n == name) {
                continue;
            }
            if let Some(material) = stage.paths(prim, name, Field::Targets).into_iter().next() {
                result.material = Some(material);
                result.strong = stage.about(prim, name, Field::BindingStrength).is_some_and(|s| s == "strongerThanDescendants");
                break;
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::encoded;

    #[test]
    fn turns_linear_colours_into_srgb() {
        assert_eq!(encoded([0.5, 0.0, 7.0], 1.0), [188, 0, 255, 255]);
        assert_eq!(encoded([0.0; 3], 0.0)[3], 1);
    }
}
