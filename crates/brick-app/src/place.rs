//! Ties the interface to the place where the player is. Panels are pieces of the ground there, boards
//! are made of the wood that grows there, and the plants on them are those of the biome, drawn from
//! the same models as in the world.

use crate::icons;
use brick_core::png::Image;
use brick_gen::{Biome, Terrain};
use brick_plants::{Habitat, SHAPES};
use brick_render::Camera;
use brick_trees::{Form, Kind};
use brick_ui::{Materials, Picture, Plant, Ui};
use brick_world::{Material, Voxel, materials};

const VARIANTS: usize = 2;

/// How the interface looks in each biome, in the order of the terrain.
pub struct Places(Vec<(Materials, Vec<Plant>)>);

impl Places {
    /// Has to be done again when the biomes or the colors of materials change.
    pub fn new(ui: &mut Ui, terrain: &Terrain, materials: &[Material]) -> Self {
        let mut pictures = icons::images().to_vec();
        let looks = terrain
            .biomes()
            .iter()
            .map(|biome| {
                let plants = draw_plants(biome, materials, &mut pictures);
                (materials_of(biome, terrain.trees(), materials), plants)
            })
            .collect();
        ui.painter.set_pictures(&pictures);
        Self(looks)
    }

    /// Lets the interface look like the place where the camera is.
    pub fn show(&self, ui: &mut Ui, terrain: &Terrain, camera: &Camera) {
        let [x, _, z] = camera.voxel();
        let here = terrain.site(x, z, 0.0).biome;
        if let Some((materials, plants)) = self.0.get(here) {
            ui.build_from(*materials, plants);
        }
    }
}

/// Where the camera is and what time it is there.
pub fn describe(terrain: &Terrain, camera: &Camera, time: f32) -> String {
    let [x, _, z] = camera.voxel();
    let minutes = (time * 60.0) as u32 % (24 * 60);
    let biome = &terrain.biome_at(x, z).name;
    format!("{biome}  ·  {}:{:02} Uhr", minutes / 60, minutes % 60)
}

/// The color of a material as on screen. `shade` is how much light falls on it.
fn color(colors: &[Material], voxel: Voxel, shade: f32) -> [f32; 3] {
    let material = &colors[usize::from(voxel)];
    // What glows is brighter than its color.
    let light = shade * (1.0 + 0.15 * material.emission);
    material
        .albedo
        .map(|c| (c * light).clamp(0.0, 1.0).powf(1.0 / 2.2))
}

fn materials_of(biome: &Biome, trees: &[Kind], colors: &[Material]) -> Materials {
    let color = |voxel| color(colors, voxel, 1.0);
    // Nobody makes boards from cactuses and mushrooms.
    let is_tree = |kind: &&Kind| !matches!(kind.form, Form::Cactus | Form::Mushroom);
    let mut kinds = biome.kinds.iter().map(|(kind, _)| &trees[*kind]);
    let wood = kinds
        .find(is_tree)
        .map_or(materials::DARK_WOOD, |kind| kind.bark);
    Materials {
        turf: color(biome.ground),
        soil: color(biome.soil),
        rock: color(biome.rock),
        wood: color(wood),
        accent: color(biome.accent),
    }
}

/// Draws what grows in a biome, and adds it to the pictures.
fn draw_plants(biome: &Biome, materials: &[Material], pictures: &mut Vec<Image>) -> Vec<Plant> {
    let mut plants = Vec::new();
    // Panels have no shore.
    let dry = |shape: &usize| !matches!(SHAPES[*shape].habitat, Habitat::Shore | Habitat::Water);
    for (shape, share) in biome.flora.iter().filter(|(shape, _)| dry(shape)) {
        for variant in 0..VARIANTS {
            let drawing = brick_plants::draw(*shape, variant, biome.ground);
            let pixel = |pixel: &Option<(Voxel, f32)>| {
                pixel.map_or([0; 4], |(voxel, shade)| {
                    let [r, g, b] = color(materials, voxel, shade).map(|c| (c * 255.0) as u8);
                    [r, g, b, 255]
                })
            };
            plants.push(Plant {
                picture: Picture(pictures.len() as u16),
                // Rare ones are what makes a biome special. A panel is too small for a fair share.
                share: share.sqrt(),
            });
            pictures.push(Image {
                width: drawing.width,
                pixels: drawing.pixels.iter().map(pixel).collect(),
            });
        }
    }
    plants
}

#[cfg(test)]
mod tests {
    use super::*;
    use brick_world::{DEFAULT_MATERIALS, parse_materials};

    #[test]
    fn every_biome_has_something_growing_on_its_panels() {
        let materials = parse_materials(DEFAULT_MATERIALS).unwrap();
        let (biomes, trees) = brick_gen::included();
        for biome in &biomes {
            let mut pictures = Vec::new();
            let plants = draw_plants(biome, &materials, &mut pictures);
            assert!(!plants.is_empty(), "{}", biome.name);
            assert_eq!(plants.len(), pictures.len());
            materials_of(biome, &trees, &materials);
        }
    }
}
