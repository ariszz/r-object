//! Character compositing (notes/render.md "Characters"): a Humanoid's body colours, Pants, Shirt and
//! ShirtGraphic drawn into the texture its body parts sample, with Studio's own compositing meshes
//! (`content/avatar/compositing`). Each of those meshes is a sheet whose positions are places on the
//! target texture (y up) and whose uv points into the clothing template: the R6 atlas (1024 x 512 units,
//! drawn 768 x 512 pixels: [`R6_WIDE`]) holds every limb, R15 has one texture per limb group (the torso 388 x 272, an arm or leg 264 x
//! 284). Drawn on the CPU, once per distinct composite (the texture cache keeps it).

use anyhow::{Result, anyhow};

use crate::scene::character::{Composite, Layer, Layout};

#[doc(hidden)]
pub use r_object_draw::render::composite::in_draw;
use in_draw::from_key;
pub use in_draw::{KEY_PREFIX, key};

/// Computes the expected stamped composite key from a scene key's recorded local-file stamps.
/// Returns `None` if any local layer image is missing from `local_keys`.
#[doc(hidden)]
pub fn expected_stamped_key(uri: &str, local_keys: &std::collections::HashMap<String, String>) -> Option<String> {
	let mut composite = from_key(uri)?;
	let mut stamped = false;
	for layer in composite.layers_mut() {
		if super::names_local_file(&layer.image) {
			layer.image = local_keys.get(&layer.image)?.clone();
			stamped = true;
		}
	}
	Some(if stamped { key(&composite) } else { uri.to_string() })
}

/// Snapshots every local clothing template layer in a composite URI before reading, returning the
/// stamped composite key and `(layer_uri -> (path, FileSnapshot))`.
#[doc(hidden)]
pub fn snapshot_layers(uri: &str) -> (String, std::collections::HashMap<String, (std::path::PathBuf, r_object_assets::FileSnapshot)>) {
	let mut snapshots = std::collections::HashMap::new();
	let Some(mut composite) = from_key(uri) else {
		return (uri.to_string(), snapshots);
	};
	let mut stamped = false;
	for layer in composite.layers_mut() {
		if let Some((path, snap)) = super::local_snapshot_for(&layer.image) {
			let raw = layer.image.clone();
			layer.image = snap.stamp.stamp_uri(&raw);
			snapshots.insert(raw, (path, snap));
			stamped = true;
		} else if super::names_local_file(&layer.image) {
			layer.image = super::content_key(&layer.image);
			stamped = true;
		}
	}
	(if stamped { key(&composite) } else { uri.to_string() }, snapshots)
}

/// A compositing mesh: positions in the sheets' units (y up), uv in its source image.
#[doc(hidden)]
pub struct Sheet {
	#[doc(hidden)]
	pub positions: Vec<[f32; 2]>,
	#[doc(hidden)]
	pub uvs: Vec<[f32; 2]>,
	#[doc(hidden)]
	pub triangles: Vec<[u32; 3]>,
}

impl Sheet {
	fn from_mesh(mesh: &r_object_mesh::Mesh) -> Sheet {
		let flip = mesh.uv_v_flipped();
		let uvs = mesh.uvs.iter().map(|&[u, v]| if flip { [u, 1.0 - v] } else { [u, v] }).collect();
		let lod = mesh.lod0();
		let triangles = lod.chunks_exact(3).map(|tri| [tri[0], tri[1], tri[2]]).collect();
		Sheet { positions: mesh.positions.iter().map(|p| [p[0], p[1]]).collect(), uvs, triangles }
	}

	/// A rectangle (x0, y0, x1, y1, y up) showing the whole source upright.
	fn quad([x0, y0, x1, y1]: [f32; 4]) -> Sheet {
		Sheet { positions: vec![[x0, y1], [x1, y1], [x1, y0], [x0, y0]], uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], triangles: vec![[0, 1, 2], [0, 2, 3]] }
	}
}

/// An RGBA image in stored (gamma) values 0..1, straight alpha.
pub struct Canvas {
	pub width: u32,
	pub height: u32,
	pub pixels: Vec<[f32; 4]>,
}

impl Canvas {
	#[doc(hidden)]
	pub fn new(width: u32, height: u32) -> Canvas {
		Canvas { width, height, pixels: vec![[0.0; 4]; (width * height) as usize] }
	}

	pub fn to_rgba8(&self) -> Vec<u8> {
		self.pixels.iter().flat_map(|pixel| pixel.map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8)).collect()
	}
}

/// A source image for a layer, RGBA8.
#[doc(hidden)]
pub struct Source {
	#[doc(hidden)]
	pub width: u32,
	#[doc(hidden)]
	pub height: u32,
	#[doc(hidden)]
	pub pixels: Vec<u8>,
}

impl Source {
	/// Bilinear, clamped to the edges, at uv (0..1, v down).
	fn sample(&self, u: f32, v: f32) -> [f32; 4] {
		let x = (u * self.width as f32 - 0.5).clamp(0.0, (self.width - 1) as f32);
		let y = (v * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
		let (x0, y0) = (x.floor() as u32, y.floor() as u32);
		let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
		let (fx, fy) = (x - x0 as f32, y - y0 as f32);
		let texel = |x: u32, y: u32| -> [f32; 4] {
			let index = ((y * self.width + x) * 4) as usize;
			[0, 1, 2, 3].map(|channel| self.pixels[index + channel] as f32 / 255.0)
		};
		let (a, b, c, d) = (texel(x0, y0), texel(x1, y0), texel(x0, y1), texel(x1, y1));
		[0, 1, 2, 3].map(|channel| {
			let top = a[channel] + (b[channel] - a[channel]) * fx;
			let bottom = c[channel] + (d[channel] - c[channel]) * fx;
			top + (bottom - top) * fy
		})
	}
}

#[doc(hidden)]
pub enum Fill<'a> {
	Solid([f32; 3]),
	Image(&'a Source, [f32; 3]),
}

/// Draws a sheet into the canvas (positions scaled by `scale`, across and down), blending its fill over what is there.
/// Pixel centres inside a triangle are covered, edges by the top-left rule (shared edges once).
#[doc(hidden)]
pub fn draw(canvas: &mut Canvas, sheet: &Sheet, units_high: f32, scale: [f32; 2], fill: &Fill) {
	let (width, height) = (canvas.width as i32, canvas.height as i32);
	for triangle in &sheet.triangles {
		let corner = |index: u32| {
			let [x, y] = sheet.positions[index as usize];
			// y up in the sheet, rows down in the canvas
			(x * scale[0], (units_high - y) * scale[1])
		};
		let (mut a, mut b, c) = (corner(triangle[0]), corner(triangle[1]), corner(triangle[2]));
		let (mut uv_a, mut uv_b, uv_c) = (sheet.uvs[triangle[0] as usize], sheet.uvs[triangle[1] as usize], sheet.uvs[triangle[2] as usize]);
		let mut area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
		if area.abs() < 1e-9 {
			continue;
		}
		if area < 0.0 {
			std::mem::swap(&mut a, &mut b);
			std::mem::swap(&mut uv_a, &mut uv_b);
			area = -area;
		}
		let x0 = (a.0.min(b.0).min(c.0).floor() as i32).max(0);
		let x1 = (a.0.max(b.0).max(c.0).ceil() as i32).min(width - 1);
		let y0 = (a.1.min(b.1).min(c.1).floor() as i32).max(0);
		let y1 = (a.1.max(b.1).max(c.1).ceil() as i32).min(height - 1);
		// the edge function of p against the edge p0 -> p1 (positive inside, the corners ordered so the
		// area is positive), and which edges own the pixel centres lying on them: of an edge shared by
		// two triangles (run in opposite directions) exactly one counts
		let edge = |p0: (f32, f32), p1: (f32, f32), p: (f32, f32)| (p1.0 - p0.0) * (p.1 - p0.1) - (p1.1 - p0.1) * (p.0 - p0.0);
		let top_left = |p0: (f32, f32), p1: (f32, f32)| (p0.1 == p1.1 && p1.0 < p0.0) || p1.1 < p0.1;
		let edges = [(b, c, top_left(b, c)), (c, a, top_left(c, a)), (a, b, top_left(a, b))];
		for y in y0..=y1 {
			for x in x0..=x1 {
				let p = (x as f32 + 0.5, y as f32 + 0.5);
				let weights = edges.map(|(p0, p1, top_left)| {
					let w = edge(p0, p1, p);
					if w > 0.0 || (w == 0.0 && top_left) { Some(w) } else { None }
				});
				let [Some(wa), Some(wb), Some(wc)] = weights else {
					continue;
				};
				let (wa, wb, wc) = (wa / area, wb / area, wc / area);
				let source = match fill {
					Fill::Solid(color) => [color[0], color[1], color[2], 1.0],
					Fill::Image(image, tint) => {
						let u = uv_a[0] * wa + uv_b[0] * wb + uv_c[0] * wc;
						let v = uv_a[1] * wa + uv_b[1] * wb + uv_c[1] * wc;
						let texel = image.sample(u, v);
						[texel[0] * tint[0], texel[1] * tint[1], texel[2] * tint[2], texel[3]]
					}
				};
				let pixel = &mut canvas.pixels[(y * width + x) as usize];
				let alpha = source[3];
				for channel in 0..3 {
					pixel[channel] = source[channel] * alpha + pixel[channel] * (1.0 - alpha);
				}
				pixel[3] = alpha + pixel[3] * (1.0 - alpha);
			}
		}
	}
}

/// Where a layout's T-shirt graphic goes: R6's compositing mesh, or (R15's torso, which has none) a
/// rectangle of the texture (x0, y0, x1, y1 in mesh units, y up), the graphic upright across it.
enum GraphicSheet {
	None,
	Mesh(&'static str),
	Quad([f32; 4]),
}

/// The compositing meshes of a layout: per body region its base (body colour) sheet, the sheets that
/// place the pants and shirt templates, and the T-shirt graphic's place.
#[doc(hidden)]
pub struct Sheets {
	#[doc(hidden)]
	pub size: (f32, f32),
	/// Pixels across per unit, where a unit down is one pixel.
	#[doc(hidden)]
	pub wide: f32,
	bases: Vec<&'static str>,
	pants: &'static str,
	shirt: &'static str,
	graphic: GraphicSheet,
}

/// How wide an R6 character's texture is, of the 1024 units its compositing meshes span: 768 pixels. An image is read once for each
/// pixel, with no smaller levels however much it shrinks, so the pixels' places decide which of its thin lines show. Measured on 43
/// pictures of R6 rigs in our own places (studio-public-api r6-clothing, Studio 0.751.0.7511593 on macOS, Edit mode, levels 1, 4, 8, 14,
/// 18 and 21, one to twelve rigs, Shirts, Pants and ShirtGraphics of 104 to 984 pixels): every one is closer than at 1024 (within 2 of
/// 255: a 512-pixel grid as a Shirt 98.4 % of the picture, not 89.3; a 256-pixel one as a ShirtGraphic 98.3, not 91.6), and 896, 640 and
/// 512 are further off. R15's are as large as their units: Roblox's default R15 body in the same clothes is within 2 on 98.7 to 100 % of
/// its torso, arms and back, and at 3/4 across or down on less of every one.
const R6_WIDE: f32 = 0.75;

#[doc(hidden)]
pub fn sheets(layout: Layout) -> Sheets {
	match layout {
		Layout::R6 => Sheets {
			size: (1024.0, 512.0),
			wide: R6_WIDE,
			bases: vec![
				"rbxasset://avatar/compositing/CompositTorsoBase.mesh",
				"rbxasset://avatar/compositing/CompositLeftArmBase.mesh",
				"rbxasset://avatar/compositing/CompositRightArmBase.mesh",
				"rbxasset://avatar/compositing/CompositLeftLegBase.mesh",
				"rbxasset://avatar/compositing/CompositRightLegBase.mesh",
			],
			pants: "rbxasset://avatar/compositing/CompositPantsTemplate.mesh",
			shirt: "rbxasset://avatar/compositing/CompositShirtTemplate.mesh",
			graphic: GraphicSheet::Mesh("rbxasset://avatar/compositing/CompositTShirt.mesh"),
		},
		Layout::R15Torso => Sheets {
			size: (388.0, 272.0),
			wide: 1.0,
			bases: vec!["rbxasset://avatar/compositing/R15CompositTorsoBase.mesh"],
			pants: "rbxasset://avatar/compositing/R15CompositTorsoBase.mesh",
			shirt: "rbxasset://avatar/compositing/R15CompositTorsoBase.mesh",
			// the template's torso front (231..359 x 74..202), where R15CompositTorsoBase puts it
			// (characters "r15-graphic-grid")
			graphic: GraphicSheet::Quad([2.0, 70.0, 130.0, 198.0]),
		},
		Layout::R15LeftArm | Layout::R15LeftLeg => Sheets {
			size: (264.0, 284.0),
			wide: 1.0,
			bases: vec!["rbxasset://avatar/compositing/R15CompositLeftArmBase.mesh"],
			pants: "rbxasset://avatar/compositing/R15CompositLeftArmBase.mesh",
			shirt: "rbxasset://avatar/compositing/R15CompositLeftArmBase.mesh",
			graphic: GraphicSheet::None,
		},
		Layout::R15RightArm | Layout::R15RightLeg => Sheets {
			size: (264.0, 284.0),
			wide: 1.0,
			bases: vec!["rbxasset://avatar/compositing/R15CompositRightArmBase.mesh"],
			pants: "rbxasset://avatar/compositing/R15CompositRightArmBase.mesh",
			shirt: "rbxasset://avatar/compositing/R15CompositRightArmBase.mesh",
			graphic: GraphicSheet::None,
		},
	}
}

/// Pixels of the composited texture per unit of the compositing meshes ([`Sheets::wide`] of it across): one, as Studio's (characters
/// "r6-grid-close": 80 % within 2 at 1, 61 % at 0.5, 72 % at 2; `R_OBJECT_TUNE_COMPOSITE_SCALE` while
/// measuring).
fn composite_scale() -> f32 {
	static SCALE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
	*SCALE.get_or_init(|| std::env::var("R_OBJECT_TUNE_COMPOSITE_SCALE").ok().and_then(|value| value.parse().ok()).unwrap_or(1.0))
}

fn load_sheet(assets: &r_object_assets::Assets, uri: &str) -> Result<Sheet> {
	let fetched = assets.fetch(uri).map_err(|error| anyhow!("{error}"))?;
	let mesh = r_object_mesh::decode_mesh(&fetched.bytes).map_err(|error| anyhow!("{uri}: {error}"))?;
	Ok(Sheet::from_mesh(&mesh))
}

fn load_source_checked(
	assets: &r_object_assets::Assets,
	uri: &str,
	snapshots: &std::collections::HashMap<String, (std::path::PathBuf, r_object_assets::FileSnapshot)>,
) -> std::result::Result<(Source, bool), super::resources::LoadError> {
	use super::resources::LoadError;
	let (fetched, verified) = match snapshots.get(uri) {
		Some((path, snap)) => {
			super::run_test_read_hook(path);
			match assets.fetch_local_with_snapshot(uri, path, *snap) {
				Ok(pair) => pair,
				Err(error) => {
					let err = anyhow!("{error}");
					return Err(if snap.still_unchanged(path) { LoadError::Cached(err) } else { LoadError::Uncached(err) });
				}
			}
		}
		None => (assets.fetch(uri).map_err(|error| LoadError::Cached(anyhow!("{error}")))?, !super::names_local_file(uri)),
	};
	let image = match r_object_image::decode(&fetched.bytes) {
		Ok(image) => image,
		Err(error) => {
			let err = anyhow!("{uri}: {error}");
			return Err(if verified { LoadError::Cached(err) } else { LoadError::Uncached(err) });
		}
	};
	let image = r_object_image::to_rgba8(&image);
	let pixels = match image.levels.into_iter().next() {
		Some(pixels) => pixels,
		None => return Err(if verified { LoadError::Cached(anyhow!("image without pixels")) } else { LoadError::Uncached(anyhow!("image without pixels")) }),
	};
	Ok((Source { width: image.width, height: image.height, pixels }, verified))
}

/// The composited texture's pixels (before mips), also returning whether all local template layers
/// matched their snapshots (`true` when no local layers exist or all verified).
#[doc(hidden)]
pub fn canvas_checked(
	assets: &r_object_assets::Assets,
	composite: &Composite,
	snapshots: &std::collections::HashMap<String, (std::path::PathBuf, r_object_assets::FileSnapshot)>,
) -> std::result::Result<(Canvas, bool), super::resources::LoadError> {
	use super::resources::LoadError;
	let sheets = sheets(composite.layout);
	// where a classic template's faces lie on an R15 body's meshes is in an install's files alone, and no documentation says:
	// without one a limb group shows its TextureID over its body colour, at the image's own size, and no clothing
	if composite.layout != Layout::R6
		&& let Some(overlay) = &composite.overlay
		&& sheets.bases[0].strip_prefix("rbxasset://").is_none_or(|sheet| assets.studio_file(sheet).is_none())
	{
		let (source, verified) = load_source_checked(assets, &overlay.image, snapshots)?;
		let (wide, high) = (source.width as f32, source.height as f32);
		let mut canvas = Canvas::new(source.width, source.height);
		for fill in [Fill::Solid(composite.colors.first().copied().unwrap_or([1.0; 3])), Fill::Image(&source, overlay.tint)] {
			draw(&mut canvas, &Sheet::quad([0.0, 0.0, wide, high]), high, [1.0; 2], &fill);
		}
		return Ok((canvas, verified));
	}
	let scale = [composite_scale() * sheets.wide, composite_scale()];
	let (units_wide, units_high) = sheets.size;
	let mut canvas = Canvas::new((units_wide * scale[0]).round() as u32, (units_high * scale[1]).round() as u32);
	for (uri, color) in sheets.bases.iter().zip(&composite.colors) {
		draw(&mut canvas, &load_sheet(assets, uri).map_err(LoadError::Cached)?, units_high, scale, &Fill::Solid(*color));
	}
	// in the compositing meshes' order (their z): pants, shirt, the T-shirt, then an R15 limb group's
	// TextureID over the whole texture (its uv are the body meshes' own)
	let graphic = match (&composite.graphic, &sheets.graphic) {
		(Some(layer), GraphicSheet::Mesh(uri)) => Some((layer, load_sheet(assets, uri).map_err(LoadError::Cached)?)),
		(Some(layer), GraphicSheet::Quad(rectangle)) => Some((layer, Sheet::quad(*rectangle))),
		_ => None,
	};
	let mut layers: Vec<(&Layer, Sheet)> = Vec::new();
	if let Some(layer) = &composite.pants {
		layers.push((layer, load_sheet(assets, sheets.pants).map_err(LoadError::Cached)?));
	}
	if let Some(layer) = &composite.shirt {
		layers.push((layer, load_sheet(assets, sheets.shirt).map_err(LoadError::Cached)?));
	}
	layers.extend(graphic);
	if let Some(layer) = &composite.overlay {
		layers.push((layer, Sheet::quad([0.0, 0.0, units_wide, units_high])));
	}
	let mut all_verified = true;
	for (layer, sheet) in layers {
		let (source, verified) = load_source_checked(assets, &layer.image, snapshots)?;
		all_verified &= verified;
		draw(&mut canvas, &sheet, units_high, scale, &Fill::Image(&source, layer.tint));
	}
	Ok((canvas, all_verified))
}

/// The composited texture's pixels (before mips).
pub fn canvas(assets: &r_object_assets::Assets, composite: &Composite) -> Result<Canvas> {
	let empty = std::collections::HashMap::new();
	match canvas_checked(assets, composite, &empty) {
		Ok((canvas, _)) => Ok(canvas),
		Err(super::resources::LoadError::Cached(e) | super::resources::LoadError::Uncached(e)) => Err(e),
	}
}

