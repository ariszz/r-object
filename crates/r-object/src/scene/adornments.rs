//! What a Roblox client draws of a SelectionBox, a SelectionSphere and the Box, Sphere, Cylinder, Cone and Line handle
//! adornments, as parts made in code ([`parts`]): unlit, their colour² at a skybox texel's radiance (render::materials
//! SHADING_UNLIT; a client's 0.5 grey reads 130, white 223, as an unlit beam's), casting no shadow and outside the
//! ambient occlusion (a Roblox client, 0.747 at level 21, 2026-12-13: the scene board's `highlight` group and probes of each
//! class; notes/render.md "Adornments"). One that is not Visible, has no Adornee, or whose Adornee is neither a part nor
//! a model of parts draws nothing.

use std::sync::{Arc, LazyLock};

use glam::{Affine3A, Quat, Vec3};
use rbx_dom_weak::Instance;
use rbx_dom_weak::types::{Axes, Faces, Ref, Variant};

use super::load::Document;
use super::collision::Triangles;
use super::{Decal, Geometry, Part, props};

/// `Enum.Material.SmoothPlastic`
const SMOOTH_PLASTIC: u32 = 272;

/// The classes drawn
const DRAWN: [&str; 15] = [
	"SelectionBox",
	"SelectionSphere",
	"SurfaceSelection",
	"SelectionPartLasso",
	"SelectionPointLasso",
	"Handles",
	"ArcHandles",
	"BoxHandleAdornment",
	"SphereHandleAdornment",
	"CylinderHandleAdornment",
	"ConeHandleAdornment",
	"PyramidHandleAdornment",
	"LineHandleAdornment",
	"ImageHandleAdornment",
	"WireframeHandleAdornment",
];

/// A Default handle with AlwaysOnTop and a SelectionSphere's outline draw four times as bright (they bloom). A SelectionSphere of the
/// default Color3 (13, 105, 172) reads 9 / 202 / 243, green and blue 3.94 and 4.0 times the unlit level through the tone curve,
/// and drawn at 4 times the radiance the AlwaysOnTop handles' cores and the glow they cast on their blocks match too: of the
/// 19 adornment cases of the recording (3d-draw/audit-adornments/2026-12-18-144153-efd1e4, and an unmodified Studio's Edit takes
/// 3d-draw/audit-adornments/2026-12-18-212044-2ad372, the same within 1 level), 12 hold at 4 times, 8 at 3.6 or 4.4, 7 at 8
/// (eight times was read off a 0.747 client's (1, 0.2, 0.6) handle without its bloom). Their colour is scaled by its root.
const BRIGHT: f32 = 2.0;

/// A SelectionSphere's radius over its adornee's smallest side, and what it adds: 1.195 studs about a 2-stud cube, 0.70
/// about a 4 x 1 x 2 part (seen from 12 studs, 134.5 and 78.5 pixels across at 720).
const SPHERE_PER_SIDE: f32 = 0.5;
const SPHERE_ADDS: f32 = 0.2;


/// Whether `class` is one of the adornment classes a client draws.
pub(super) fn is_drawn_class(class: &str) -> bool {
	DRAWN.contains(&class)
}

/// Whether `part` is an adornment's piece ([`parts`]: its class the adornment's) or an attachment's sphere ([`attachment`]).
pub(crate) fn is_piece(part: &Part) -> bool {
	DRAWN.contains(&part.class.as_str()) || matches!(part.class.as_str(), "Attachment" | "Bone")
}

/// How wide a Visible attachment's sphere is: the docs say "small", no more, so this is r-object's own choice until a Studio
/// recording gives it.
const ATTACHMENT_WIDTH: f32 = 0.4;

/// Whether an instance is an attachment that shows.
pub(super) fn is_visible_attachment(instance: &Instance) -> bool {
	matches!(instance.class.as_str(), "Attachment" | "Bone") && props::bool(instance, "Visible", false)
}

/// Attachment.Visible: "When set to true, the attachment renders as a small green sphere at its world position during gameplay"
/// (create.roblox.com/docs/reference/engine/classes/Attachment#Visible), drawn as a SphereHandleAdornment is.
pub(super) fn attachment(document: &Document, referent: Ref, instance: &Instance) -> Option<Part> {
	if !is_visible_attachment(instance) {
		return None;
	}
	let at = super::beams::world_cframe(document, referent)?.translation;
	let path = document.path_of(referent);
	let mut pieces = Pieces { path: &path, class: instance.class.as_str(), adorned: Adorned::default(), double_sided: false, parts: Vec::new() };
	pieces.piece(Affine3A::from_translation(at.into()), Vec3::splat(ATTACHMENT_WIDTH), Geometry::Ball, Vec3::Y, 0.0, 1.0);
	pieces.parts.pop()
}

/// The adornee's frame and box: a part's own; a model's (or a folder's) parts' box in world axes, about its middle.
fn adornee(document: &Document, adornee: Ref) -> Option<(Affine3A, Vec3)> {
	let instance = document.dom.get_by_ref(adornee)?;
	if props::is_a(instance, "BasePart") {
		return Some((props::cframe(instance, "CFrame")?, props::vec3(instance, "Size", Vec3::new(4.0, 1.0, 2.0))));
	}
	let (mut low, mut high) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
	let mut stack = instance.children().to_vec();
	while let Some(referent) = stack.pop() {
		let Some(child) = document.dom.get_by_ref(referent) else {
			continue;
		};
		stack.extend_from_slice(child.children());
		if !props::is_a(child, "BasePart") {
			continue;
		}
		let Some(frame) = props::cframe(child, "CFrame") else {
			continue;
		};
		let half = props::vec3(child, "Size", Vec3::new(4.0, 1.0, 2.0)) * 0.5;
		for corner in 0..8 {
			let local = Vec3::new(if corner & 1 == 0 { -half.x } else { half.x }, if corner & 2 == 0 { -half.y } else { half.y }, if corner & 4 == 0 { -half.z } else { half.z });
			let world = frame.transform_point3(local);
			low = low.min(world);
			high = high.max(world);
		}
	}
	(low.x <= high.x).then(|| (Affine3A::from_translation((low + high) * 0.5), high - low))
}

/// One way a piece differs from an ordinary part: what an adornment's Shading, AlwaysOnTop and ZIndex ask for, and the two shapes
/// whose place depends on the camera.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Adorned {
	/// Lit by the scene instead of drawn in its plain colour.
	pub lit: bool,
	/// Drawn over the world without a depth test, higher ones later.
	pub on_top: Option<i32>,
	/// The width of a line in pixels of the view, or 0 for other pieces. A line starts one stud wide and is scaled as it is drawn.
	pub pixels: f32,
	/// A ball's outline ([`outline`]): the hole in its middle, as a share of its radius, 0 for none.
	pub outline: Option<f32>,
	/// Darker the more a face turns from the camera (render::materials::SHADING_FACING).
	pub facing: bool,
}

/// The order of what XRay and XRayShaded draw: over the world, below every AlwaysOnTop.
const XRAY: i32 = -1;

/// The draw pass and colour multiplier. Only Default shading honours the legacy AlwaysOnTop flag.
/// ZIndex -1 cancels its draw order but leaves its brightness alone.
fn shown(instance: &Instance) -> (Adorned, f32) {
	let z_index = props::i32(instance, "ZIndex", -1).min(10);
	let shading = props::enum_value(instance, "Shading", 0);
	let legacy_on_top = shading == 0 && props::bool(instance, "AlwaysOnTop", false);
	let adorned = match shading {
		0 => Adorned { on_top: (legacy_on_top && z_index >= 0).then_some(z_index), ..Default::default() },
		1 => Adorned { lit: true, ..Default::default() },
		2 => Adorned { on_top: Some(XRAY), ..Default::default() },
		3 => Adorned { lit: true, on_top: Some(XRAY), ..Default::default() },
		_ => Adorned { on_top: Some(z_index.max(0)), ..Default::default() },
	};
	(adorned, if legacy_on_top { BRIGHT } else { 1.0 })
}

/// GuiBase3d.Visible hides an adornment and those below it.
fn visible(document: &Document, instance: &Instance) -> bool {
	let mut current = Some(instance);
	while let Some(adornment) = current.filter(|instance| props::is_a(instance, "GuiBase3d")) {
		if !props::bool(adornment, "Visible", true) {
			return false;
		}
		current = document.dom.get_by_ref(adornment.parent());
	}
	true
}

/// Triangles in the space of a unit box, as the other shapes are, its Z along a handle's own.
#[derive(Default)]
struct Shape {
	mesh: Triangles,
	key: u64,
}

impl Shape {
	fn new(parameters: &[u32]) -> Self {
		let key = parameters.iter().flat_map(|value| value.to_le_bytes()).fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ byte as u64).wrapping_mul(0x100_0000_01b3));
		Self { mesh: Triangles::default(), key }
	}

	/// A flat polygon with at least three corners, facing `outwards`. Corners may coincide (a ring's innermost faces where its hole
	/// closes to a point): the first corner's triangle with any area gives the normal.
	fn face(&mut self, corners: &[Vec3], outwards: Vec3) {
		let Some(normal) = (2..corners.len()).map(|index| (corners[index - 1] - corners[0]).cross(corners[index] - corners[0])).find(|normal| normal.length_squared() > 1e-12).map(Vec3::normalize) else {
			return;
		};
		let turned = normal.dot(outwards) < 0.0;
		let normal = if turned { -normal } else { normal };
		let first = self.mesh.positions.len() as u32;
		for &corner in corners {
			self.mesh.positions.push(corner.into());
			self.mesh.normals.push(normal.into());
			self.mesh.colors.push([255; 4]);
		}
		for index in 1..corners.len() as u32 - 1 {
			let (b, c) = if turned { (index + 1, index) } else { (index, index + 1) };
			self.mesh.indices.extend([first, first + b, first + c]);
		}
	}

	fn geometry(self) -> Geometry {
		Geometry::Collision { mesh: Arc::new(self.mesh), key: self.key, initial_size: Vec3::ONE }
	}
}

fn around(angle: f32, radius: f32, z: f32) -> Vec3 {
	Vec3::new(angle.cos() * radius, angle.sin() * radius, z)
}

/// The unlit cylinder and cone handles have a corner every 15 degrees. Both front views in the scene board
/// (adorn-cyl-front and adorn-cone-front, Studio 0.751.0.7511587) show a regular 24-gon, also seen from the
/// side and after rotation. The 270 degree cylinder with a hole has 18 steps on both rims (adorn-cyl-angle).
const HANDLE_SIDES: u32 = 24;
static CYLINDER_HANDLE: LazyLock<Geometry> = LazyLock::new(|| sector(360.0, 0.0, HANDLE_SIDES));
static CONE_HANDLE: LazyLock<Geometry> = LazyLock::new(|| spike(HANDLE_SIDES, 0.0, false));

/// A cylinder along Z with a hole `inner` of its radius wide, over `angle` degrees.
fn sector(angle: f32, inner: f32, sides: u32) -> Geometry {
	let angle = angle.clamp(0.0, 360.0);
	let inner = inner.clamp(0.0, 1.0) * 0.5;
	let steps = (angle / 360.0 * sides as f32).ceil().max(1.0) as u32;
	let mut shape = Shape::new(&[1, angle.to_bits(), inner.to_bits(), steps]);
	let at = |step: u32| (angle * step as f32 / steps as f32).to_radians();
	for step in 0..steps {
		let (a, b) = (at(step), at(step + 1));
		let middle = around((a + b) * 0.5, 1.0, 0.0);
		shape.face(&[around(a, 0.5, -0.5), around(b, 0.5, -0.5), around(b, 0.5, 0.5), around(a, 0.5, 0.5)], middle);
		if inner > 0.0 {
			shape.face(&[around(a, inner, -0.5), around(b, inner, -0.5), around(b, inner, 0.5), around(a, inner, 0.5)], -middle);
		}
		for (z, out) in [(-0.5, Vec3::NEG_Z), (0.5, Vec3::Z)] {
			let cap = [around(a, inner, z), around(a, 0.5, z), around(b, 0.5, z), around(b, inner, z)];
			shape.face(if inner > 0.0 { &cap } else { &cap[..3] }, out);
		}
	}
	if angle < 360.0 {
		for (end, out) in [(0.0, Vec3::NEG_Y), (angle.to_radians(), around(angle.to_radians() + std::f32::consts::FRAC_PI_2, 1.0, 0.0))] {
			shape.face(&[around(end, inner, -0.5), around(end, 0.5, -0.5), around(end, 0.5, 0.5), around(end, inner, 0.5)], out);
		}
	}
	shape.geometry()
}

/// Sides rising from a base at +Z to a point at -Z, as many as the base has, with the base itself unless it's open.
fn spike(sides: u32, turned: f32, open: bool) -> Geometry {
	let mut shape = Shape::new(&[2, sides, turned.to_bits(), open as u32]);
	let at = |side: u32| around(std::f32::consts::TAU * side as f32 / sides as f32 + turned, 0.5, 0.5);
	for side in 0..sides {
		let (a, b) = (at(side), at(side + 1));
		shape.face(&[a, b, Vec3::new(0.0, 0.0, -0.5)], (a + b) * 0.5 - Vec3::new(0.0, 0.0, 0.5));
		if open {
			// the inside of a shell shows through its missing base
			shape.face(&[a, b, Vec3::new(0.0, 0.0, -0.5)], Vec3::new(0.0, 0.0, 0.5) - (a + b) * 0.5);
		}
	}
	if !open {
		shape.face(&(0..sides).map(at).collect::<Vec<_>>(), Vec3::Z);
	}
	shape.geometry()
}

/// The unlit sphere handle has 18 sides around Z and nine steps from pole to pole. In adorn-sphere-front
/// (Studio 0.751.0.7511587) the projected corners are 230.81 pixels from the centre, the flats 227.30.
/// The same radius scale gives the rim in SphereHandleAdornment-offset-rotated and the exposed caps
/// where the sphere meets its block in audit-adornments.
static SPHERE_HANDLE: LazyLock<Geometry> = LazyLock::new(|| {
	const SIDES: u32 = 18;
	const STEPS: u32 = SIDES / 2;
	const RADIUS: f32 = 0.5 * 1.01589;
	let mut shape = Shape::new(&[5, SIDES, RADIUS.to_bits()]);
	let at = |side: u32, step: u32| {
		let turn = std::f32::consts::TAU * (side % SIDES) as f32 / SIDES as f32;
		let (r, z) = (std::f32::consts::PI * step as f32 / STEPS as f32).sin_cos();
		around(turn, r * RADIUS, z * RADIUS)
	};
	for side in 0..SIDES {
		let rim = |step| [at(side, step), at(side + 1, step)];
		let [a, b] = rim(1);
		shape.face(&[Vec3::Z * RADIUS, a, b], Vec3::Z);
		for step in 1..STEPS - 1 {
			let [a, b] = rim(step);
			let [c, d] = rim(step + 1);
			shape.face(&[a, c, d, b], a + d);
		}
		let [a, b] = rim(STEPS - 1);
		shape.face(&[Vec3::NEG_Z * RADIUS, b, a], Vec3::NEG_Z);
	}
	shape.geometry()
});

/// How wide a SelectionSphere's outline is, in studs: a pixel shows it where the ray through its centre passes the ball's middle no
/// nearer than the radius less this, so a ball of a radius up to this one shows whole. About a 2-stud cube (radius 1.2) the takes of the
/// scene board's highlight/adorn-selsphere-opaque and -alone show the hole for every ray up to 0.1994 studs from the middle and the
/// outline for every one from 0.2006, and highlight/selectionsphere, seen from another side, agrees. About a 1.5-stud ball (radius
/// 0.95) the disc is whole (tricks/selsphere-default and -fill-0.5).
const OUTLINE_WIDTH: f32 = 1.0;

/// What [`Adorned::outline`] says of a ball of `radius` studs. The outline is the sphere handle's mesh ([`SPHERE_HANDLE`]) with
/// each pixel's own ray against the true ball inside it (mesh.wgsl `fs_ball_outline`): a pixel shows by the mesh's share of its
/// four samples, but only where the ray through its centre meets the ball. Of the 181 pixels on the rim in the scene board's
/// tricks/selsphere-default, a client's differ from that in 8, from the mesh alone in 118; the ball that fits best has the radius
/// itself, to 0.05 %, there and in highlight/adorn-selsphere-wide, -opaque and -alone, which had no part in finding the rule.
fn outline(radius: f32) -> f32 {
	(radius - OUTLINE_WIDTH).max(0.0) / radius
}

/// The middles of a box's faces, by NormalId: the way out and its axis.
const FACES: [Vec3; 6] = [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z];

/// How far a Handles' arrows and spheres and an ArcHandles' arcs stand off their adornee, and how big they are, in studs: the docs
/// name no sizes.
const HANDLE_GAP: f32 = 1.5;
const HANDLE_SIZE: f32 = 0.75;
const ARC_WIDTH: f32 = 0.12;

// The visible sides of a line end at the projected front rim. A cap would fill the gap seen
// at the far end in line-widths. Its round section also sets how it meets the block in audit-adornments.
static LINE_HANDLE: LazyLock<Geometry> = LazyLock::new(|| {
	let mut shape = Shape::new(&[4, HANDLE_SIDES]);
	let angle = |step: u32| std::f32::consts::TAU * step as f32 / HANDLE_SIDES as f32;
	for step in 0..HANDLE_SIDES {
		let (a, b) = (angle(step), angle(step + 1));
		shape.face(&[around(a, 0.5, -0.5), around(b, 0.5, -0.5), around(b, 0.5, 0.5), around(a, 0.5, 0.5)], around((a + b) * 0.5, 1.0, 0.0));
	}
	shape.geometry()
});

/// The frame whose -Z points along `direction` from `at`.
fn towards(at: Vec3, direction: Vec3) -> Affine3A {
	Affine3A::from_rotation_translation(Quat::from_rotation_arc(Vec3::NEG_Z, direction), at)
}

fn adorned_handles(pieces: &mut Pieces, instance: &Instance, frame: Affine3A, size: Vec3, color: Vec3, transparency: f32) {
	let half = size * 0.5;
	if instance.class == "ArcHandles" {
		let axes = match props::get(instance, "Axes") {
			Some(Variant::Axes(axes)) => *axes,
			_ => Axes::all(),
		};
		let across = 2.0 * (half.max_element() + HANDLE_GAP);
		for (axis, shown) in [(Vec3::X, axes.contains(Axes::X)), (Vec3::Y, axes.contains(Axes::Y)), (Vec3::Z, axes.contains(Axes::Z))] {
			if shown {
				pieces.piece(frame * towards(Vec3::ZERO, axis), Vec3::new(across, across, ARC_WIDTH), sector(360.0, 1.0 - 2.0 * ARC_WIDTH / across, 48), color, transparency, 1.0);
			}
		}
		return;
	}
	let faces = match props::get(instance, "Faces") {
		Some(Variant::Faces(faces)) => *faces,
		_ => Faces::all(),
	};
	let arrows = props::enum_value(instance, "Style", 0) == 1;
	for (face, out) in [Faces::RIGHT, Faces::TOP, Faces::BACK, Faces::LEFT, Faces::BOTTOM, Faces::FRONT].into_iter().zip(FACES) {
		if !faces.contains(face) {
			continue;
		}
		let at = out * (half.dot(out.abs()) + HANDLE_GAP);
		if arrows {
			pieces.piece(frame * towards(at, out), Vec3::new(HANDLE_SIZE, HANDLE_SIZE, 1.5 * HANDLE_SIZE), Geometry::Cone, color, transparency, 1.0);
		} else {
			pieces.piece(frame * Affine3A::from_translation(at), Vec3::splat(HANDLE_SIZE), Geometry::Ball, color, transparency, 1.0);
		}
	}
}

/// What a SelectionLasso runs from: the torso of its Humanoid's character.
fn lasso_start(document: &Document, instance: &Instance) -> Option<Vec3> {
	let humanoid = document.dom.get_by_ref(props::reference(instance, "Humanoid")?)?;
	let character = document.dom.get_by_ref(humanoid.parent())?;
	let parts: Vec<&Instance> = character.children().iter().filter_map(|&child| document.dom.get_by_ref(child)).filter(|child| props::is_a(child, "BasePart")).collect();
	let torso = ["Torso", "UpperTorso", "HumanoidRootPart"].into_iter().find_map(|name| parts.iter().find(|part| part.name == name))?;
	Some(props::cframe(torso, "CFrame")?.translation.into())
}

fn lasso(pieces: &mut Pieces, document: &Document, instance: &Instance, color: Vec3) {
	let end = match instance.class.as_str() {
		"SelectionPointLasso" => Some(props::vec3(instance, "Point", Vec3::ZERO)),
		_ => props::reference(instance, "Part").and_then(|part| adornee(document, part)).map(|(frame, _)| Vec3::from(frame.translation)),
	};
	let (Some(start), Some(end)) = (lasso_start(document, instance), end) else {
		return;
	};
	let length = start.distance(end);
	pieces.adorned.pixels = LASSO_PIXELS;
	pieces.piece(towards((start + end) * 0.5, (end - start).normalize_or(Vec3::NEG_Z)), Vec3::new(1.0, 1.0, length), Geometry::Block, color, 0.0, 1.0);
}

const LASSO_PIXELS: f32 = 2.0;

/// How much larger than its adornee a SelectionBox's surface is, in studs along each axis (a Roblox client 0.751: of 0.006 to
/// 0.014 and of 1.0005 times the size, 0.01 leaves the fewest edge pixels off on a 3 x 1 x 1.5 block and on a 2-stud cube, the
/// scene board's tricks/selbox-line-transparent and highlight/adorn-selbox-transparent).
const SELECTION_SURFACE_ADDS: f32 = 0.01;

/// Every piece of the adornment `instance`.
pub(super) fn parts(document: &Document, referent: Ref, instance: &Instance) -> Vec<Part> {
	let class = instance.class.as_str();
	if !DRAWN.contains(&class) || !visible(document, instance) {
		return Vec::new();
	}
	let path = document.path_of(referent);
	let color = props::color(instance, "Color3", Vec3::new(13.0, 105.0, 172.0) / 255.0);
	let transparency = props::f32(instance, "Transparency", 0.0);
	let mut pieces = Pieces { path: &path, class, adorned: Adorned::default(), double_sided: props::bool(instance, "DoubleSided", false), parts: Vec::new() };
	if matches!(class, "SelectionPartLasso" | "SelectionPointLasso") {
		lasso(&mut pieces, document, instance, color);
		return pieces.parts;
	}
	// (a WireframeHandleAdornment draws "onto a BasePart (including Terrain) or into the Workspace": the Workspace's points are
	// the world's)
	let into_workspace = class == "WireframeHandleAdornment"
		&& props::reference(instance, "Adornee").and_then(|target| document.dom.get_by_ref(target)).is_some_and(|target| target.class == "Workspace");
	let placed = if into_workspace { Some((Affine3A::IDENTITY, Vec3::ZERO)) } else { props::reference(instance, "Adornee").and_then(|target| adornee(document, target)) };
	let Some((frame, size)) = placed else {
		return Vec::new();
	};
	match class {
		"SelectionBox" => {
			let thickness = props::f32(instance, "LineThickness", 0.15).max(0.0);
			let surface = props::f32(instance, "SurfaceTransparency", 1.0);
			if surface < 1.0 {
				pieces.piece(frame, size + SELECTION_SURFACE_ADDS, Geometry::Block, props::color(instance, "SurfaceColor3", color), surface, 1.0);
			}
			if thickness > 0.0 {
				let half = size * 0.5;
				for axis in 0..3 {
					let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
					for (sb, sc) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
						let mut at = Vec3::ZERO;
						at[b] = half[b] * sb;
						at[c] = half[c] * sc;
						let mut bar = Vec3::splat(2.0 * thickness);
						// the bars along X run past the corners and the others stop against them, which a see-through line shows:
						// each corner is drawn once, with the ends of the bars it stops showing through (a Roblox client 0.751,
						// the scene board's tricks/selbox-line-transparent and highlight/adorn-selbox-transparent)
						bar[axis] = if axis == 0 { size[axis] + 2.0 * thickness } else { size[axis] - 2.0 * thickness };
						if bar[axis] > 0.0 {
							pieces.piece(frame * Affine3A::from_translation(at), bar, Geometry::Block, color, transparency, 1.0);
						}
					}
				}
			}
		}
		"SelectionSphere" => {
			let radius = SPHERE_PER_SIDE * size.min_element() + SPHERE_ADDS;
			// (the mesh turns with the adornee: about highlight/selectionsphere's cube, 25 degrees round, the surface's pole shows round
			// where it pokes out of the face it points at)
			let at = frame;
			// the surface, unlit: the sphere handle's mesh at half the adornee's smallest side, without what the outline adds. The outline writes no
			// depth (render's `transparent`), so a see-through surface, drawn after it, shows over it though it lies behind, and an
			// opaque one, drawn before, under it. About a 1.5-stud ball (the scene board's tricks/selsphere-*; an unmodified
			// Studio's two Edit takes and our own automation tool's take, the same within 1 level), a cyan surface (0, 0.8, 1) at
			// SurfaceTransparency 0.5 tints the outline's disc from its middle out to the part's own radius, 9 / 202 / 243 to
			// 2 / 201 / 236, but for spots where the middles of the mesh's facets dip into the round part; at 0 under a cyan outline the disc is the outline's alone.
			pieces.piece(at, Vec3::splat(2.0 * SPHERE_PER_SIDE * size.min_element()), SPHERE_HANDLE.clone(), props::color(instance, "SurfaceColor3", color), props::f32(instance, "SurfaceTransparency", 1.0), 1.0);
			pieces.adorned.outline = Some(outline(radius));
			pieces.piece(at, Vec3::splat(2.0 * radius), SPHERE_HANDLE.clone(), color, transparency, BRIGHT);
		}
		"SurfaceSelection" => {
			// a frame round the face: a bar SURFACE_BAR square along each of its edges, reaching to their outer sides
			let out = FACES[props::enum_value(instance, "TargetSurface", 0).min(5) as usize];
			let axis = if out.x != 0.0 { 0 } else if out.y != 0.0 { 1 } else { 2 };
			let middle = out * (size * 0.5).dot(out.abs());
			// its Transparency does nothing, whatever GuiBase3d.Transparency's docs say: the bars read the same at 0 and 0.5 (the
			// scene board's tricks/surfacesel-Top and -transparent, two Studio Edit takes) and show whole at 1 (tricks/surfacesel-t-1)
			let transparency = 0.0;
			pieces.adorned.facing = true;
			for along in [(axis + 1) % 3, (axis + 2) % 3] {
				let side = 3 - axis - along;
				for sign in [-1.0f32, 1.0] {
					let mut at = middle;
					at[side] = sign * size[side] * 0.5;
					let mut bar = Vec3::splat(SURFACE_BAR);
					bar[along] = size[along] + SURFACE_BAR;
					pieces.piece(frame * Affine3A::from_translation(at), bar, Geometry::Block, color, transparency, 1.0);
				}
			}
		}
		"Handles" | "ArcHandles" => {
			pieces.adorned.on_top = Some(0);
			adorned_handles(&mut pieces, instance, frame, size, color, transparency);
		}
		_ => {
			let shift = props::vec3(instance, "SizeRelativeOffset", Vec3::ZERO) * size * 0.5;
			let at = frame * Affine3A::from_translation(shift) * props::cframe(instance, "CFrame").unwrap_or(Affine3A::IDENTITY);
			let (adorned, bright) = shown(instance);
			pieces.adorned = adorned;
			match class {
				"BoxHandleAdornment" => pieces.piece(at, props::vec3(instance, "Size", Vec3::ONE), Geometry::Block, color, transparency, bright),
				"SphereHandleAdornment" => {
					let radius = props::f32(instance, "Radius", 1.0);
					let shape = if pieces.adorned.lit { Geometry::Ball } else { SPHERE_HANDLE.clone() };
					pieces.piece(at, Vec3::splat(2.0 * radius), shape, color, transparency, bright);
				}
				"CylinderHandleAdornment" => {
					let (radius, height) = (props::f32(instance, "Radius", 1.0), props::f32(instance, "Height", 1.0));
					let (angle, inner) = (props::f32(instance, "Angle", 360.0), props::f32(instance, "InnerRadius", 0.0));
					// Keep the smooth normals of the solid primitives when lit. The handle meshes have flat faces.
					let solid = angle >= 360.0 && inner <= 0.0;
					if solid && pieces.adorned.lit {
						let turn = Affine3A::from_quat(Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2));
						pieces.piece(at * turn, Vec3::new(height, 2.0 * radius, 2.0 * radius), Geometry::Cylinder, color, transparency, bright);
					} else if angle > 0.0 && inner < radius {
						let shape = if solid {
							CYLINDER_HANDLE.clone()
						} else {
							sector(angle, inner / radius, if pieces.adorned.lit { 48 } else { HANDLE_SIDES })
						};
						pieces.piece(at, Vec3::new(2.0 * radius, 2.0 * radius, height), shape, color, transparency, bright);
					}
				}
				"ConeHandleAdornment" => {
					let (radius, height) = (props::f32(instance, "Radius", 0.5), props::f32(instance, "Height", 2.0));
					let shape = if props::bool(instance, "Hollow", false) {
						spike(32, 0.0, true)
					} else if pieces.adorned.lit {
						Geometry::Cone
					} else {
						CONE_HANDLE.clone()
					};
					pieces.piece(at * Affine3A::from_translation(Vec3::new(0.0, 0.0, -height * 0.5)), Vec3::new(2.0 * radius, 2.0 * radius, height), shape, color, transparency, bright);
				}
				"PyramidHandleAdornment" => {
					let sides = props::i32(instance, "Sides", 4).clamp(3, 32) as u32;
					let (across, height) = (props::f32(instance, "Size", 1.0), props::f32(instance, "Height", 1.0));
					// Size is the base's width from one side to the one across: a square's own side
					let half_turn = std::f32::consts::PI / sides as f32;
					let width = across / half_turn.cos();
					pieces.piece(at * Affine3A::from_translation(Vec3::new(0.0, 0.0, -height * 0.5)), Vec3::new(width, width, height), spike(sides, half_turn, false), color, transparency, bright);
				}
				"LineHandleAdornment" => {
					let length = props::f32(instance, "Length", 5.0);
					pieces.adorned.pixels = props::f32(instance, "Thickness", 1.0).max(0.0);
					if pieces.adorned.pixels > 0.0 {
						// (drawn on top, but no brighter: an AlwaysOnTop line shows its Color3 as one that isn't, unlike the other
						// handles, recording 3d-draw/audit-adornments/2026-12-18-144153-efd1e4)
						let shape = if pieces.adorned.lit { Geometry::Block } else { LINE_HANDLE.clone() };
						pieces.piece(at * Affine3A::from_translation(Vec3::new(0.0, 0.0, -length * 0.5)), Vec3::new(1.0, 1.0, length), shape, color, transparency, 1.0);
					}
				}
				"WireframeHandleAdornment" => {
					// Scale: "a scale of Vector3.new(1, 2, 1) will scale the adornment twice its normal size on the Y axis"; each line
					// keeps the Color3, Transparency and Thickness it was drawn with, its width in pixels at any distance
					let scale = props::vec3(instance, "Scale", Vec3::ONE);
					for line in wire_lines(&props::string(instance, WIRE_LINES).unwrap_or_default()) {
						let (from, to) = (line.from * scale, line.to * scale);
						let length = from.distance(to);
						pieces.adorned.pixels = line.thickness.max(0.0);
						if pieces.adorned.pixels > 0.0 && length > 0.0 {
							pieces.piece(at * towards((from + to) * 0.5, (to - from) / length), Vec3::new(1.0, 1.0, length), Geometry::Block, line.color, line.transparency, bright);
						}
					}
				}
				"ImageHandleAdornment" => {
					let [width, height] = props::vec2(instance, "Size", [1.0, 1.0]);
					let image = props::content(instance, &["ImageContent", "Image"]).unwrap_or_else(|| DEFAULT_IMAGE.into());
					pieces.image(at, Vec3::new(width, height, FACE_DEPTH), image, color, transparency);
				}
				_ => {}
			}
		}
	}
	pieces.parts
}

/// The lines a WireframeHandleAdornment holds, which its methods draw and no property keeps: a recording writes them as this
/// property, a string of one line per line drawn, each eleven numbers apart by spaces: its start and end relative to the
/// adornee's centre (x y z twice), the Color3 (r g b, 0 to 1), Transparency and Thickness it was drawn with (r-engine's
/// recorder; a `set` of it changes them, as `AddLine` and `Clear` do).
pub const WIRE_LINES: &str = "WireframeLines";

/// One line of [`WIRE_LINES`].
#[derive(Clone, Copy, Debug, PartialEq)]
struct WireLine {
	from: Vec3,
	to: Vec3,
	color: Vec3,
	transparency: f32,
	thickness: f32,
}

/// The lines of a [`WIRE_LINES`] string; a line that is not eleven numbers is left out.
fn wire_lines(text: &str) -> Vec<WireLine> {
	text.lines()
		.filter_map(|line| {
			let numbers: Vec<f32> = line.split_ascii_whitespace().map(str::parse).collect::<Result<_, _>>().ok()?;
			let &[fx, fy, fz, tx, ty, tz, r, g, b, transparency, thickness] = numbers.as_slice() else {
				return None;
			};
			Some(WireLine { from: Vec3::new(fx, fy, fz), to: Vec3::new(tx, ty, tz), color: Vec3::new(r, g, b), transparency, thickness })
		})
		.collect()
}

/// How deep the flat pieces are: an image.
const FACE_DEPTH: f32 = 0.02;
/// A SurfaceSelection's bars, square, in studs: on the Top of a 3-stud cube the frame reaches 0.2 studs past each edge, outwards
/// and upwards, its back bar 502.9-508.5 and 513.3 pixels down where the recording shows 502.5-508, 512, the front one
/// 546-552 and 561.7 for 546.5-552.5 and 562, its sides 1721.6-1814.6 across for 1722-1814 (0.15 or 0.25 studs are 2 pixels
/// off; recording 3d-draw/audit-adornments/2026-12-18-144153-efd1e4). The docs give no size; one adornee size was recorded.
const SURFACE_BAR: f32 = 0.4;
/// ImageHandleAdornment.ImageContent "defaults to" this one.
const DEFAULT_IMAGE: &str = "rbxasset://textures/SurfacesDefault.png";

struct Pieces<'a> {
	path: &'a str,
	class: &'a str,
	adorned: Adorned,
	double_sided: bool,
	parts: Vec<Part>,
}

impl Pieces<'_> {
	/// An image on the front of a flat piece that itself doesn't show, and on its back where the adornment is double-sided.
	fn image(&mut self, cframe: Affine3A, size: Vec3, texture: String, color: Vec3, transparency: f32) {
		let count = self.parts.len();
		self.piece(cframe, size, Geometry::Block, color, 0.0, 1.0);
		let double_sided = self.double_sided;
		for part in &mut self.parts[count..] {
			part.transparency = 1.0;
			for face in [5, 2].into_iter().take(1 + double_sided as usize) {
				part.decals.push(Decal { face, texture: texture.clone(), color, transparency, z_index: 1, tiling: None, uv_offset: [0.0; 2], uv_scale: [1.0; 2], surface: Default::default() });
			}
		}
	}

	fn piece(&mut self, cframe: Affine3A, size: Vec3, geometry: Geometry, color: Vec3, transparency: f32, bright: f32) {
		if !size.is_finite() || size.min_element() <= 0.0 || !cframe.is_finite() || transparency >= 1.0 {
			return;
		}
		self.parts.push(Part {
			path: self.path.to_string(),
			class: self.class.to_string(),
			cframe,
			size,
			geometry,
			color: color * bright,
			material: SMOOTH_PLASTIC,
			own_material: None,
			material_variant: String::new(),
			transparency: transparency.max(0.0),
			reflectance: 0.0,
			cast_shadow: false,
			shadow_only: false,
			double_sided: self.double_sided,
			adorned: Some(self.adorned),
			texture: None,
			vertex_color: Vec3::ONE,
			surface_appearance: None,
			decals: Vec::new(),
			surfaces: [0; 6],
			skeleton: None,
			body_part: None,
			composite: None,
			in_character: false,
			seed: super::part_seed(Vec3::from(cframe.translation), size),
			collision: None,
			referent: None,
		});
	}
}

#[cfg(test)]
mod tests {
	use glam::{Affine3A, Vec3};
	use rbx_dom_weak::InstanceBuilder;
	use rbx_dom_weak::types::{CFrame, Color3, Matrix3, Vector3};

	use crate::scene::Geometry;
	use crate::scene::build::{ModelBuilder, PartSpec};

	fn cframe(x: f32, y: f32, z: f32) -> CFrame {
		CFrame::new(Vector3::new(x, y, z), Matrix3::identity())
	}

	/// What `adornment` draws about `adornee`
	fn pieces_of(adornee: PartSpec, adornment: InstanceBuilder) -> Vec<std::sync::Arc<crate::scene::Part>> {
		let mut model = ModelBuilder::new("Adorned");
		let target = model.part(&adornee);
		let adornment = model.child(model.model, adornment);
		model.set(adornment, "Adornee", target);
		let scene = crate::scene::extract::extract(&model.into_document());
		scene.parts.iter().filter(|part| super::is_piece(part)).cloned().collect()
	}

	#[test]
	fn an_unlit_sphere_handle_projects_eighteen_sides_about_its_z_axis() {
		let part = &pieces_of(PartSpec::default(), InstanceBuilder::new("SphereHandleAdornment").with_property("Radius", 2.0f32))[0];
		let Geometry::Collision { mesh, .. } = &part.geometry else { panic!("missing sphere handle mesh") };
		// adorn-sphere-front, 720 pixels high at 30 degrees, 12 studs away. Check the corners and the flats.
		let focal = 360.0 / 15.0f32.to_radians().tan();
		for step in 0..36 {
			let (y, x) = (step as f32 * 10.0).to_radians().sin_cos();
			let reach = mesh.positions.iter().map(|&point| {
				let p = Vec3::from(point) * part.size;
				(x * p.x + y * p.y) * focal / (12.0 - p.z)
			}).fold(0.0f32, f32::max);
			let expected = if step % 2 == 0 { 230.81 } else { 227.30 };
			assert!((reach - expected).abs() < 0.05, "step {step}: {reach}");
		}
	}

	#[test]
	fn an_unlit_sphere_handle_is_closed_and_faces_outwards() {
		let Geometry::Collision { mesh, .. } = &*super::SPHERE_HANDLE else { panic!("missing sphere handle mesh") };
		// Each flat face has its own vertices. Match edges by position across faces, including both poles and the seam.
		let mut edges = std::collections::HashSet::new();
		assert_eq!(mesh.indices.len(), 18 * (2 + 7 * 2) * 3);
		for triangle in mesh.indices.as_chunks::<3>().0 {
			let [a, b, c] = triangle.map(|i| Vec3::from(mesh.positions[i as usize]));
			assert!((b - a).cross(c - a).dot(a) > 0.0, "inward or empty triangle {triangle:?}");
			let [a, b, c] = [a, b, c].map(|p| p.to_array().map(f32::to_bits));
			for edge in [(a, b), (b, c), (c, a)] {
				assert!(edges.insert(edge), "duplicate edge at {triangle:?}");
			}
		}
		assert!(edges.iter().all(|&(a, b)| edges.contains(&(b, a))), "open sphere handle");
	}

	#[test]
	fn only_unlit_sphere_handles_share_the_faceted_mesh() {
		use rbx_dom_weak::types::Enum;

		let Geometry::Collision { mesh: shared, key: shared_key, .. } = &*super::SPHERE_HANDLE else { panic!("missing sphere handle mesh") };
		// Default with and without the legacy override, Shaded, XRay, XRayShaded and AlwaysOnTop.
		for (shading, on_top, layer) in [(0, false, None), (0, true, Some(3)), (1, false, None), (2, false, Some(-1)), (3, false, Some(-1)), (4, false, Some(3))] {
			let part = &pieces_of(PartSpec::default(), InstanceBuilder::new("SphereHandleAdornment")
				.with_property("Radius", if on_top { 2.0f32 } else { 1.0 })
				.with_property("AlwaysOnTop", on_top)
				.with_property("ZIndex", 3i32)
				.with_property("Shading", Enum::from_u32(shading)))[0];
			let lit = matches!(shading, 1 | 3);
			let adorned = part.adorned.unwrap();
			assert_eq!((adorned.lit, adorned.on_top), (lit, layer), "Shading {shading}, AlwaysOnTop {on_top}");
			if lit {
				assert!(matches!(part.geometry, Geometry::Ball), "Shading {shading}");
			} else {
				let Geometry::Collision { mesh, key, .. } = &part.geometry else { panic!("missing mesh for Shading {shading}") };
				assert!(std::sync::Arc::ptr_eq(mesh, shared) && key == shared_key, "Shading {shading}");
			}
		}
	}

	#[test]
	fn a_rotated_sphere_handle_covers_the_recorded_rim() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::cframe;
		use glam::Vec2;

		let shift = Affine3A::from_translation(Vec3::Y * 1.5);
		let adornee = PartSpec { size: Vec3::splat(2.0), cframe: shift * Affine3A::from_rotation_y(25f32.to_radians()), ..Default::default() };
		let offset = shift * Affine3A::from_rotation_y(45f32.to_radians()) * Affine3A::from_rotation_z(30f32.to_radians());
		let part = &pieces_of(adornee, InstanceBuilder::new("SphereHandleAdornment").with_property("Radius", 1.5f32).with_property("CFrame", cframe(offset)))[0];
		let Geometry::Collision { mesh, .. } = &part.geometry else { panic!("missing sphere handle mesh") };
		let camera = CameraSpec::LookAt { eye: [5.0, 4.0, 7.0], target: [0.0, 1.5, 0.0], fov: 50.0 }.place(None, 640, 360);
		let projection = camera.view_projection(640.0 / 360.0);
		let screen: Vec<_> = mesh.positions.iter().map(|&point| {
			let p = projection.project_point3(part.cframe.transform_point3(Vec3::from(point) * part.size));
			Vec2::new(320.0 * (1.0 + p.x), 180.0 * (1.0 - p.y))
		}).collect();
		// Screen Y increases downwards, so front faces wind clockwise.
		let covered = |p: Vec2| mesh.indices.as_chunks::<3>().0.iter().any(|triangle| {
			let [a, b, c] = triangle.map(|i| screen[i as usize] - p);
			a.perp_dot(b) <= 0.0 && b.perp_dot(c) <= 0.0 && c.perp_dot(a) <= 0.0
		});
		// SphereHandleAdornment-offset-rotated, both automation takes of Studio 0.751.0.7511587. Above the cube the first pixel is
		// solid (31, 223, 158), the second mixed with sky (91, 212, 185). Check the four sample locations.
		let hits = |x, y| [(3.0, 1.0), (7.0, 3.0), (1.0, 5.0), (5.0, 7.0)].iter()
			.filter(|&&(dx, dy)| covered(Vec2::new(x, y) + Vec2::new(dx, dy) / 8.0)).count();
		assert_eq!(hits(328.0, 43.0), 4);
		assert!((1..4).contains(&hits(353.0, 51.0)));
	}

	#[test]
	fn a_three_quarter_cylinder_handle_keeps_the_spacing_of_both_rims() {
		let part = &pieces_of(PartSpec::default(), InstanceBuilder::new("CylinderHandleAdornment")
			.with_property("Radius", 1.5f32)
			.with_property("Height", 2.0f32)
			.with_property("InnerRadius", 0.8f32)
			.with_property("Angle", 270.0f32))[0];
		let Geometry::Collision { mesh, .. } = &part.geometry else { panic!("missing cylinder mesh") };
		// adorn-cyl-angle: both rims have 18 chords, each spanning 15 degrees.
		for radius in [0.8f32, 1.5] {
			let mut corners = [false; 19];
			for &[x, y, z] in &mesh.positions {
				if z == 0.5 && (x.hypot(y) * part.size.x - radius).abs() < 1e-5 {
					let step = y.atan2(x).to_degrees().rem_euclid(360.0) / 15.0;
					assert!((step - step.round()).abs() < 1e-5, "unexpected rim vertex at {x}, {y}");
					corners[step.round() as usize] = true;
				}
			}
			assert!(corners.iter().all(|&present| present), "rim of radius {radius}: {corners:?}");
		}
	}

	/// Each class's pieces as a client draws them about a 2-stud cube at (0, 1.5, 0): a SelectionBox's twelve edges
	/// 2 x LineThickness square, those along X reaching past the corners and the others stopping against them, and its faces at
	/// SurfaceTransparency; a SelectionSphere's
	/// outline, 1 stud wide; the handles in their CFrame (a cylinder along Z, a cone's base at its origin and its point along -Z, a line
	/// along -Z), AlwaysOnTop ones and the sphere [`super::BRIGHT`] times as bright; nothing invisible or unadorned.
	#[test]
	fn adornments_draw_their_pieces_about_the_adornee() {
		let mut model = ModelBuilder::new("Adorned");
		let root = model.model;
		let target = model.part(&PartSpec { name: "T".into(), size: Vec3::splat(2.0), cframe: Affine3A::from_translation(Vec3::new(0.0, 1.5, 0.0)), ..Default::default() });
		let adorn = |model: &mut ModelBuilder, builder: InstanceBuilder| {
			let instance = model.child(root, builder);
			model.set(instance, "Adornee", target);
			instance
		};
		adorn(&mut model, InstanceBuilder::new("SelectionBox").with_name("Box").with_property("LineThickness", 0.3f32).with_property("SurfaceTransparency", 0.5f32).with_property("Color3", Color3::new(0.1, 0.6, 1.0)));
		adorn(&mut model, InstanceBuilder::new("SelectionSphere").with_name("Sphere").with_property("Color3", Color3::new(0.0, 1.0, 0.0)));
		adorn(&mut model, InstanceBuilder::new("BoxHandleAdornment").with_name("Handle").with_property("Size", Vector3::new(3.0, 1.0, 1.0)).with_property("CFrame", cframe(0.0, 1.0, 0.0)).with_property("AlwaysOnTop", true).with_property("Color3", Color3::new(0.5, 0.5, 0.5)));
		adorn(&mut model, InstanceBuilder::new("CylinderHandleAdornment").with_name("Cylinder").with_property("Radius", 1.0f32).with_property("Height", 4.0f32));
		adorn(&mut model, InstanceBuilder::new("ConeHandleAdornment").with_name("Cone").with_property("Radius", 1.0f32).with_property("Height", 2.0f32));
		adorn(&mut model, InstanceBuilder::new("LineHandleAdornment").with_name("Line").with_property("Length", 4.0f32).with_property("Thickness", 10.0f32));
		adorn(&mut model, InstanceBuilder::new("BoxHandleAdornment").with_name("Hidden").with_property("Visible", false));
		model.child(root, InstanceBuilder::new("BoxHandleAdornment").with_name("Unadorned"));
		let scene = crate::scene::extract::extract(&model.into_document());
		let pieces = |name: &str| scene.parts.iter().filter(|part| part.path.ends_with(name) && super::is_piece(part)).cloned().collect::<Vec<_>>();
		let at = |part: &crate::scene::Part| Vec3::from(part.cframe.translation);

		let selection = pieces("Box");
		assert_eq!(selection.len(), 13, "twelve edges and the faces");
		let faces = selection.iter().find(|part| part.transparency == 0.5).expect("the faces");
		assert!((faces.size - Vec3::splat(2.01)).abs().max_element() < 1e-5);
		let edges: Vec<_> = selection.iter().filter(|part| part.transparency == 0.0).collect();
		assert_eq!(edges.len(), 12);
		assert!(edges.iter().all(|edge| {
			let along = (0..3).find(|&axis| (at(edge) - Vec3::new(0.0, 1.5, 0.0))[axis].abs() < 1e-5).expect("on an edge");
			let mut size = Vec3::splat(0.6);
			size[along] = if along == 0 { 2.6 } else { 1.4 };
			(edge.size - size).abs().max_element() < 1e-5
		}));
		assert!(edges.iter().all(|edge| {
			let mut off = (at(edge) - Vec3::new(0.0, 1.5, 0.0)).abs().to_array();
			off.sort_by(f32::total_cmp);
			off[0].abs() < 1e-5 && (off[1] - 1.0).abs() < 1e-5 && (off[2] - 1.0).abs() < 1e-5
		}), "on the cube's edges");

		let sphere = pieces("Sphere");
		assert!(sphere.len() == 1 && sphere[0].adorned.is_some_and(|adorned| adorned.outline.is_some()), "an outline, its surface unseen");
		assert!((sphere[0].size - Vec3::splat(2.4)).abs().max_element() < 1e-5 && (sphere[0].color.y - super::BRIGHT).abs() < 1e-5);
		// (its radius 1.2: the surface shows from the rim 1 stud in, a hole of 0.2 left in the middle)
		let hole = sphere[0].adorned.and_then(|adorned| adorned.outline).unwrap();
		assert!((hole - 0.2f32 / 1.2).abs() < 1e-6, "the outline's hole: {hole}");
		assert!(sphere[0].geometry == *super::SPHERE_HANDLE, "the sphere handle's mesh round it");

		// its surface is a ball of the adornee's half side, and the outline of a ball up to 1 stud in radius has no hole
		let spheres = pieces_of(PartSpec { size: Vec3::new(1.5, 4.0, 2.0), ..Default::default() }, InstanceBuilder::new("SelectionSphere").with_property("SurfaceTransparency", 0.5f32));
		let (surface, outline): (Vec<_>, Vec<_>) = spheres.iter().partition(|part| part.adorned.is_some_and(|adorned| adorned.outline.is_none()));
		assert!(surface.iter().chain(&outline).all(|part| part.geometry == *super::SPHERE_HANDLE));
		assert!(surface.len() == 1 && outline.len() == 1 && (surface[0].size - Vec3::splat(1.5)).abs().max_element() < 1e-5 && (outline[0].size - Vec3::splat(1.9)).abs().max_element() < 1e-5);
		assert_eq!(outline[0].adorned.and_then(|adorned| adorned.outline), Some(0.0), "the disc is whole");

		// a SurfaceSelection's Transparency does nothing
		for transparency in [0.0f32, 0.5, 1.0] {
			let bars = pieces_of(PartSpec::default(), InstanceBuilder::new("SurfaceSelection").with_property("Transparency", transparency));
			assert!(bars.len() == 4 && bars.iter().all(|bar| bar.transparency == 0.0), "Transparency {transparency}");
		}

		let handle = &pieces("Handle")[0];
		assert!((at(handle) - Vec3::new(0.0, 2.5, 0.0)).length() < 1e-5 && handle.size == Vec3::new(3.0, 1.0, 1.0));
		assert!((handle.color.x - 0.5 * super::BRIGHT).abs() < 1e-5, "AlwaysOnTop draws brighter: {:?}", handle.color);
		let cylinder = &pieces("Cylinder")[0];
		assert!(cylinder.cframe.transform_vector3(Vec3::Z).distance(Vec3::Z) < 1e-5, "along Z");
		assert_eq!(cylinder.size, Vec3::new(2.0, 2.0, 4.0));
		let cone = &pieces("Cone")[0];
		assert_eq!(cone.size, Vec3::splat(2.0));
		for part in [cylinder, cone] {
			let Geometry::Collision { mesh, .. } = &part.geometry else { panic!("missing handle mesh") };
			assert!(mesh.positions.contains(&[0.0, 0.0, -0.5]), "the cylinder's far cap centre or the cone's tip");
			// Viewed along Z, the rim reaches its radius at each corner and falls back between them.
			for step in 0..48 {
				let angle = (step as f32 * 7.5).to_radians();
				let extent = mesh.positions.iter().filter(|p| p[2] == 0.5).map(|p| p[0] * angle.cos() + p[1] * angle.sin()).fold(f32::MIN, f32::max);
				let expected = if step % 2 == 0 { 0.5 } else { 0.5 * 7.5f32.to_radians().cos() };
				assert!((extent - expected).abs() < 1e-5, "{} at {angle}: {extent}", part.class);
			}
		}
		assert!((at(cone) - Vec3::new(0.0, 1.5, -1.0)).length() < 1e-5, "its middle halfway to its point: {:?}", at(cone));
		let line = &pieces("Line")[0];
		let Geometry::Collision { mesh, .. } = &line.geometry else { panic!("missing line tube") };
		assert_eq!(mesh.indices.len(), 24 * 6);
		for face in mesh.indices.chunks_exact(3) {
			let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(mesh.positions[face[i] as usize]));
			let normal = (b - a).cross(c - a);
			assert!(normal.dot(a) > 0.0 && normal.z.abs() < 1e-6, "only outward sides, no caps");
		}
		assert!((at(line) - Vec3::new(0.0, 1.5, -2.0)).length() < 1e-5 && (line.size.z - 4.0).abs() < 1e-5 && line.adorned.is_some_and(|adorned| adorned.pixels == 10.0));
		assert!(pieces("Hidden").is_empty() && pieces("Unadorned").is_empty());
		assert!(scene.parts.iter().chain(&spheres).filter(|part| super::is_piece(part)).all(|part| !part.cast_shadow));
	}
}
