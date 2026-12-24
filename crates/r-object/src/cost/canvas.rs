//! Which objects of a GUI in the world Roblox draws, by where they stand on its canvas: one wholly out of it, or of what an
//! ancestor of it clips to, is left out, whatever the GUI's own ClipsDescendants says, and one a pixel in draws whole (client
//! 0.751: a frame, an image and a text at nineteen places of a BillboardGui and of a SurfaceGui). An object goes by its place before
//! it is turned. Only what the objects' own properties and the simplest layouts say is worked out here: an object whose place
//! something else decides counts as in.

use rbx_dom_weak::Instance;
use rbx_dom_weak::types::{UDim, Variant};

use crate::scene::load::Document;
use crate::scene::props;

/// Where something lies along one axis, in GUI pixels: its start and its length; none where not worked out.
type Span = Option<(f32, f32)>;

/// How far in an object has to stand to draw, in GUI pixels: less than what rounding leaves of one that ends on the edge.
const IN: f32 = 0.01;

/// `Enum.AutomaticSize`: X 1, Y 2, XY 3.
const AUTOMATIC: [u32; 2] = [1, 2];

/// Where an object of a GUI, or its canvas, stands.
#[derive(Clone, Copy, Debug)]
pub(super) struct Area {
	spans: [Span; 2],
	/// The UIScales over what is in it, together.
	scale: f32,
	/// What the canvas and the clipping objects above leave to draw on, along each axis: from and to.
	clip: [(f32, f32); 2],
}

impl Area {
	/// A canvas of `size` GUI pixels. (One of no size draws what stands over its point.)
	pub(super) fn canvas(size: [f32; 2]) -> Self {
		let size = size.map(|length| if length.is_finite() { length.max(0.0) } else { 0.0 });
		Self { spans: size.map(|length| Some((0.0, length))), scale: 1.0, clip: size.map(|length| (0.0, length)) }
	}

	/// A canvas of which nothing is known: everything draws.
	pub(super) fn unknown() -> Self {
		Self { spans: [None; 2], scale: 1.0, clip: [(f32::NEG_INFINITY, f32::INFINITY); 2] }
	}

	/// Whether Roblox draws an object that stands here.
	pub(super) fn drawn(&self) -> bool {
		self.spans.iter().zip(self.clip).all(|(span, (from, to))| match span {
			Some((start, length)) => *start < to - IN && start + length > from + IN,
			None => from <= to,
		})
	}

	/// The area its children are placed in, from its own: narrowed by what it clips to unless it is `turned` (Roblox clips to no
	/// turned object), scrolled and padded.
	pub(super) fn within(&self, document: &Document, object: &Instance, turned: bool) -> Self {
		let mut area = *self;
		let scrolls = object.class == "ScrollingFrame";
		let clips = !turned && (object.class == "CanvasGroup" || props::bool(object, "ClipsDescendants", scrolls));
		let padding = child(document, object, "UIPadding");
		for (axis, sides) in [["PaddingLeft", "PaddingRight"], ["PaddingTop", "PaddingBottom"]].into_iter().enumerate() {
			let Some((mut start, mut length)) = area.spans[axis] else { continue };
			if clips {
				area.clip[axis] = (area.clip[axis].0.max(start), area.clip[axis].1.min(start + length));
			}
			if scrolls {
				let canvas = props::udim2(object, "CanvasSize").unwrap_or([0.0, 0.0, 2.0, 0.0]);
				start -= props::vec2(object, "CanvasPosition", [0.0; 2])[axis];
				length = length.max(canvas[axis * 2] * length + canvas[axis * 2 + 1] * area.scale);
			}
			if let Some(padding) = padding {
				let [before, after] = sides.map(|side| pixels(udim(padding, side), length, area.scale));
				(start, length) = (start + before, (length - before - after).max(0.0));
			}
			area.spans[axis] = Some((start, length));
		}
		area
	}

	/// Where each of `objects`, the GuiObjects of one parent, stands in this area of it, by the layout beside them if there is one.
	pub(super) fn place(&self, document: &Document, siblings: &[&Instance], objects: &[&Instance]) -> Vec<Self> {
		let layout = |class: &str| siblings.iter().copied().find(|sibling| sibling.class.as_str() == class);
		if ["UIGridLayout", "UITableLayout", "UIPageLayout"].into_iter().any(|class| layout(class).is_some()) {
			return objects.iter().map(|_| Self { spans: [None; 2], ..*self }).collect();
		}
		let mut placed: Vec<Self> = objects.iter().map(|object| self.object(document, object)).collect();
		if let Some(list) = layout("UIListLayout") {
			self.list(document, list, objects, &mut placed);
		}
		placed
	}

	/// Where an object stands by its own Size, Position and AnchorPoint, and by the UIScale and the constraints in it.
	fn object(&self, document: &Document, object: &Instance) -> Self {
		let own = child(document, object, "UIScale").map_or(1.0, |scale| props::f32(scale, "Scale", 1.0));
		let [size, position] = ["Size", "Position"].map(|name| props::udim2(object, name).unwrap_or_default());
		let anchor = props::vec2(object, "AnchorPoint", [0.0; 2]);
		let automatic = props::enum_value(object, "AutomaticSize", 0);
		let room = self.spans.map(|span| span.map(|(_, length)| length));
		let mut lengths = [0, 1].map(|axis| {
			let length = (size[axis * 2] * room[axis]? + size[axis * 2 + 1] * self.scale) * own;
			(automatic & AUTOMATIC[axis] == 0).then_some(length)
		});
		if let Some(limits) = child(document, object, "UISizeConstraint") {
			let [least, most] = [("MinSize", 0.0), ("MaxSize", f32::INFINITY)].map(|(name, fallback)| props::vec2(limits, name, [fallback; 2]).map(|limit| limit * self.scale * own));
			lengths = [0, 1].map(|axis| lengths[axis].map(|length: f32| length.min(most[axis]).max(least[axis])));
		}
		if let Some(ratio) = child(document, object, "UIAspectRatioConstraint") {
			// Enum.AspectType: FitWithinMaxSize 0, ScaleWithParentSize 1
			let within = if props::enum_value(ratio, "AspectType", 0) == 0 { lengths } else { room };
			let ratio = props::f32(ratio, "AspectRatio", 1.0).max(1e-6);
			lengths = match within {
				[Some(wide), Some(high)] => [Some(wide.min(high * ratio)), Some(high.min(wide / ratio))],
				_ => [None; 2],
			};
		}
		let spans = [0, 1].map(|axis| {
			let ((start, room), length) = (self.spans[axis]?, lengths[axis]?);
			Some((start + position[axis * 2] * room + position[axis * 2 + 1] * self.scale - anchor[axis] * length, length))
		});
		Self { spans, scale: self.scale * own, clip: self.clip }
	}

	/// Moves the objects of a UIListLayout to their places in its row or column.
	fn list(&self, document: &Document, list: &Instance, objects: &[&Instance], placed: &mut [Self]) {
		// Enum.FillDirection: Horizontal 0, Vertical 1
		let along = (props::enum_value(list, "FillDirection", 1) as usize).min(1);
		let across = 1 - along;
		let mut shown: Vec<usize> = (0..objects.len()).filter(|&index| props::bool(objects[index], "Visible", true)).collect();
		// Enum.SortOrder: Name 0, LayoutOrder 2
		match props::enum_value(list, "SortOrder", 0) {
			0 => shown.sort_by(|&a, &b| objects[a].name.cmp(&objects[b].name)),
			_ => shown.sort_by_key(|&index| props::i32(objects[index], "LayoutOrder", 0)),
		}
		let stretched = props::bool(list, "Wraps", false)
			|| ["HorizontalFlex", "VerticalFlex"].into_iter().any(|name| props::enum_value(list, name, 0) != 0)
			|| shown.iter().any(|&index| child(document, objects[index], "UIFlexItem").is_some());
		// how much of the room left over stands before them (Center 0, Left or Top 1, Right or Bottom 2)
		let before = ["HorizontalAlignment", "VerticalAlignment"].map(|name| match props::enum_value(list, name, 1) {
			0 => 0.5,
			1 => 0.0,
			_ => 1.0,
		});
		let lengths: Option<Vec<f32>> = shown.iter().map(|&index| placed[index].spans[along].map(|(_, length)| length)).collect();
		let row: Option<Vec<(f32, f32)>> = self.spans[along].zip(lengths).filter(|_| !stretched).map(|((start, room), lengths)| {
			let gap = pixels(udim(list, "Padding"), room, self.scale);
			let whole = lengths.iter().sum::<f32>() + gap * lengths.len().saturating_sub(1) as f32;
			let mut at = start + (room - whole) * before[along];
			let place = |length: f32| {
				let start = at;
				at += length + gap;
				(start, length)
			};
			lengths.into_iter().map(place).collect()
		});
		for (order, &index) in shown.iter().enumerate() {
			let spans = &mut placed[index].spans;
			spans[along] = row.as_ref().map(|row| row[order]);
			spans[across] = self.spans[across].zip(spans[across]).filter(|_| !stretched).map(|((start, room), (_, length))| (start + (room - length) * before[across], length));
		}
	}
}

/// The first child of `object` of a class.
fn child<'a>(document: &'a Document, object: &Instance, class: &str) -> Option<&'a Instance> {
	object.children().iter().filter_map(|&child| document.dom.get_by_ref(child)).find(|child| child.class.as_str() == class)
}

fn udim(instance: &Instance, name: &str) -> UDim {
	match props::get(instance, name) {
		Some(Variant::UDim(value)) => *value,
		_ => UDim::new(0.0, 0),
	}
}

/// What a UDim comes to in `room` pixels under a UIScale.
fn pixels(length: UDim, room: f32, scale: f32) -> f32 {
	length.scale * room + length.offset as f32 * scale
}

#[cfg(test)]
mod tests {
	use super::*;
	use rbx_dom_weak::InstanceBuilder;
	use rbx_dom_weak::types::{Enum, UDim2, Vector2};

	fn offset(x: i32, y: i32) -> UDim2 {
		UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y))
	}

	fn frame(name: &str, at: (i32, i32), size: (i32, i32)) -> InstanceBuilder {
		InstanceBuilder::new("Frame").with_name(name).with_property("Position", offset(at.0, at.1)).with_property("Size", offset(size.0, size.1))
	}

	/// The names of the objects of a 200 x 50 canvas that draw, in the tree's order.
	fn drawn(objects: Vec<InstanceBuilder>) -> Vec<String> {
		fn walk(document: &Document, parent: &Instance, area: &Area, drawn: &mut Vec<String>) {
			let children: Vec<&Instance> = parent.children().iter().filter_map(|&child| document.dom.get_by_ref(child)).collect();
			let objects: Vec<&Instance> = children.iter().copied().filter(|child| props::is_a(child, "GuiObject")).collect();
			for (object, place) in objects.iter().zip(area.place(document, &children, &objects)) {
				if place.drawn() {
					drawn.push(object.name.clone());
				}
				walk(document, object, &place.within(document, object, props::f32(object, "Rotation", 0.0) != 0.0), drawn);
			}
		}
		let document = Document::new(rbx_dom_weak::WeakDom::new(InstanceBuilder::new("BillboardGui").with_children(objects)));
		let mut names = Vec::new();
		walk(&document, document.dom.root(), &Area::canvas([200.0, 50.0]), &mut names);
		names
	}

	/// The places of a 40 x 20 frame at which client 0.751 drew it, on a BillboardGui and on a SurfaceGui, with their ClipsDescendants
	/// on and off.
	#[test]
	fn what_stands_out_of_its_canvas_does_not_draw() {
		for ((x, y), shows) in [
			((80, 15), true),
			((-39, 15), true),
			((-40, 15), false),
			((-100, 15), false),
			((80, -19), true),
			((80, -20), false),
			((199, 15), true),
			((200, 15), false),
			((80, 49), true),
			((80, 50), false),
			((-300, -300), false),
		] {
			assert_eq!(drawn(vec![frame("a", (x, y), (40, 20))]).len() == 1, shows, "at {x}, {y}");
		}
		// turned, it goes by where it stood: a bar above the canvas stays out though its end comes in
		assert!(drawn(vec![frame("a", (50, -20), (100, 10)).with_property("Rotation", 90.0f32)]).is_empty());
	}

	/// In a frame out of the canvas and in one that clips (client 0.751).
	#[test]
	fn an_object_goes_by_its_own_place_and_by_what_clips_it() {
		let holder = |at, clips, inner| frame("holder", at, (60, 30)).with_property("ClipsDescendants", clips).with_child(frame("a", inner, (40, 20)));
		let shows = |at, clips, inner| drawn(vec![holder(at, clips, inner)]).contains(&"a".to_string());
		assert!(shows((0, -40), false, (0, 30)), "in the canvas from a holder out of it");
		assert!(!shows((0, -40), true, (0, 30)), "the holder clips it");
		assert!(shows((100, 10), false, (-50, 0)));
		assert!(!shows((100, 10), true, (-50, 0)));
	}

	/// A row of icons over an enemy's bar, as games lay it out: a scaled bar, a scrolling row above it aligned to the right.
	#[test]
	fn scales_lists_and_padding_place_objects() {
		let icons = || {
			InstanceBuilder::new("ScrollingFrame")
				.with_name("icons")
				.with_property("Position", UDim2::new(UDim::new(0.0, -4), UDim::new(0.0, -5)))
				.with_property("Size", UDim2::new(UDim::new(1.0, 8), UDim::new(1.0, 14)))
				.with_property("CanvasSize", offset(0, 0))
				.with_children([
					InstanceBuilder::new("UIPadding").with_property("PaddingTop", UDim::new(0.0, 5)).with_property("PaddingRight", UDim::new(0.0, 4)),
					InstanceBuilder::new("UIListLayout").with_property("FillDirection", Enum::from_u32(0)).with_property("HorizontalAlignment", Enum::from_u32(2)),
					InstanceBuilder::new("Frame").with_name("icon").with_property("Size", offset(30, 25)).with_child(
						InstanceBuilder::new("Frame").with_name("count").with_property("AnchorPoint", Vector2::new(0.0, 1.0)).with_property("AutomaticSize", Enum::from_u32(1)).with_property("Position", UDim2::new(UDim::new(0.5, 0), UDim::new(1.0, 7))).with_property("Size", offset(0, 12)),
					),
				])
		};
		let bars = |row: i32| {
			let row = frame("row", (224, row), (184, 25)).with_property("AnchorPoint", Vector2::new(1.0, 1.0)).with_child(icons());
			frame("bars", (0, 0), (248, 26)).with_children([InstanceBuilder::new("UIScale").with_property("Scale", 0.8f32), row])
		};
		// 7 above the bar the row's frame reaches in, not its icon nor the count that ends on the canvas's edge
		assert_eq!(drawn(vec![bars(-7)]), ["bars", "icons"]);
		assert_eq!(drawn(vec![bars(0)]), ["bars", "icons", "count"]);
		assert_eq!(drawn(vec![bars(10)]), ["bars", "row", "icons", "icon", "count"]);
	}
}
