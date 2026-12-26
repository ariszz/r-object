//! What the crate `scene` has of `scene::extract`, which itself is in `extract`

use super::*;
use glam::Vec3;
use rbx_dom_weak::Instance;
use rbx_dom_weak::types::Ref;

/// Whether the world's walk goes no further into `referent`: a GUI holds no world geometry. Parts and emitters under a
/// ScreenGui, a Frame or a ViewportFrame that stands in Workspace draw nothing in the world (Studio 0.751 play test,
/// Scene Analysis passes); only a ViewportFrame draws its content, into its own frame. A game parks its map under one
/// to take it out of the world. A model file that is only a GUI object still shows what is in it.
#[doc(hidden)]
pub fn walk_stops(document: &Document, referent: Ref, class: &str) -> bool {
	props::class_is_a(class, "LayerCollector") || (props::class_is_a(class, "GuiObject") && (document.is_place || document.roots != [referent]))
}

/// A part's Size (Part's default without one).
#[doc(hidden)]
pub fn part_size(instance: &Instance) -> Vec3 {
	props::vec3(instance, "Size", Vec3::new(4.0, 1.0, 2.0))
}

#[doc(hidden)]
pub fn current_seed(instance: &Instance) -> Option<u64> {
	let cframe = props::cframe(instance, "CFrame")?;
	Some(super::super::part_seed(Vec3::from(cframe.translation), part_size(instance)))
}

/// A saved part carries the name as MaterialVariantSerialized. The public property's default is "".
#[doc(hidden)]
pub fn material_variant_name(instance: &Instance) -> String {
	["MaterialVariantSerialized", "MaterialVariant"].iter().find_map(|name| props::string(instance, name).filter(|value| !value.is_empty())).unwrap_or_default()
}

/// `MaterialService.Use2022Materials` as its document holds it: under the name a file does (`Use2022MaterialsXml`) or the
/// property's own, which a live scene's instances have ([`super::load::normalize_typed_instance`]). Off, its default, where
/// the service has neither.
#[doc(hidden)]
pub fn uses_2022(service: &Instance) -> bool {
	let held = ["Use2022MaterialsXml", "Use2022Materials"].iter().find_map(|name| service.properties.get(&rbx_dom_weak::ustr(name)));
	matches!(held, Some(rbx_dom_weak::types::Variant::Bool(true)))
}
