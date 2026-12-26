//! What the crate `render` has of `render::guis`, which itself is in `effects`

use super::*;
use anyhow::Result;
use glam::Vec3;
use parking_lot::Mutex;
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;
use super::super::Prepared;
use super::super::chrome::ChromeJob;
use super::super::chrome::ChromeState;
use super::super::chrome::ClipGuis;
use super::super::chrome::ahead;
use super::super::chrome::jobs;
use super::super::chrome::states;
use super::super::ids::Readback;
use super::super::ids::copy_out;
use wgpu::util::DeviceExt;

/// Only a picture travels between frames. The view always plans the visible
/// quads, their corners, clipping, sort order and ViewportFrames anew.
#[derive(Default)]
#[doc(hidden)]
pub struct WindowGuis {
	#[doc(hidden)]
	pub pending: Option<std::sync::mpsc::Receiver<ResolvedGuis>>,
	#[doc(hidden)]
	pub displays: HashMap<Display, DisplayState>,
	/// Images the GPU cache does not keep (one drawn without some of its fonts),
	/// held while a view still asks for them: drawn anew for every frame, a
	/// window would never be done with them, and a ScreenGui would flicker.
	#[doc(hidden)]
	pub unkept: GuiTextures,
}

// Paths need not be unique. Count equal names in scene order, before culling.
// Keep views separate and never carry overflowing pixels into a clipped canvas.
#[derive(PartialEq, Eq, Hash)]
#[doc(hidden)]
pub struct Display {
	path: String,
	ordinal: usize,
	view: usize,
	surface: bool,
	clips: bool,
}

#[derive(Default)]
#[doc(hidden)]
pub struct DisplayState {
	picture: Option<Moment>,
	request: Option<Moment>,
	/// Its last update could not be drawn.
	failed: bool,
}

/// One moment of a display: its image and what it draws over each framed
/// ViewportFrame. They change together, so they are shown together. The worlds
/// in the frames are always the current ones.
struct Moment {
	key: GuiKey,
	/// By the frame's index in the GUI's viewports.
	overs: Vec<(usize, Option<GuiKey>)>,
	/// The frames of the GUI's viewports then, by index: what its image numbers so (scene::guis::VIEWPORT_ATTRIBUTE).
	frames: Vec<rbx_dom_weak::types::Ref>,
	textures: Vec<(GuiKey, Arc<GuiTexture>)>,
	sampled: Instant,
}

impl Moment {
	fn of(draw: &GuiDraw, gui: &Gui, sampled: Instant) -> Self {
		let frames = gui.viewports.iter().map(|viewport| viewport.frame).collect();
		Self { key: draw.key, overs: draw.framed.iter().map(|framed| (framed.viewport, framed.over)).collect(), frames, textures: Vec::new(), sampled }
	}

	/// Takes its images out of `found`; whether its own is there. What draws
	/// over a frame can be missing only where drawing it failed.
	fn fill(&mut self, found: &GuiTextures) -> bool {
		let keys = std::iter::once(self.key).chain(self.overs.iter().filter_map(|(_, over)| *over));
		self.textures = keys.filter_map(|key| Some((key, found.get(&key)?.clone()))).collect();
		found.contains_key(&self.key)
	}

	/// `draw` with these images: on today's quad, over today's worlds. Every
	/// frame's world stays in view: one the picture does not know yet has nothing
	/// drawn over it until the next. Each frame is known by itself, not its
	/// place: the picture's own frames' worlds lie where it drew their
	/// backgrounds, whatever frames came or went since.
	fn put_on(&self, draw: &mut GuiDraw, gui: &Gui, textures: &mut GuiTextures) {
		// A moving billboard can change resolution every frame. Map the
		// picture's margins onto today's canvas.
		if draw.key.extent() != self.key.extent() {
			draw.corners = draw.corners_in(self.key.extent());
		}
		draw.key = self.key;
		draw.numbers = Some(gui.viewports.iter().map(|viewport| self.frames.iter().position(|frame| *frame == viewport.frame)).collect());
		for at in 0..draw.framed.len() {
			let number = draw.number(draw.framed[at].viewport);
			draw.framed[at].over = number.and_then(|number| self.overs.iter().find(|(viewport, _)| *viewport == number)).and_then(|(_, over)| *over);
		}
		textures.extend(self.textures.iter().cloned());
	}
}

impl WindowGuis {
	#[doc(hidden)]
	pub fn collect(&mut self) -> ResolvedGuis {
		use std::sync::mpsc::TryRecvError;
		let Some(pending) = &self.pending else { return Default::default() };
		let result = match pending.try_recv() {
			Ok(result) => result,
			Err(TryRecvError::Empty) => return Default::default(),
			Err(TryRecvError::Disconnected) => (HashMap::new(), vec!["GUI worker stopped".into()], HashMap::new()),
		};
		self.pending = None;
		for display in self.displays.values_mut() {
			// Publish even if the animation has already moved on. Requiring
			// the current hash here would starve a continuously changing GUI.
			if let Some(mut picture) = display.request.take() {
				display.failed = !picture.fill(&result.0);
				if !display.failed {
					display.picture = Some(picture);
				}
			}
		}
		result
	}

	/// At most one batch per clip. While it runs there is no queue of
	/// intermediate animation frames. Its successor samples the latest scene.
	#[doc(hidden)]
	pub fn resolve(&mut self, renderer: &Renderer, scene: &Scene, plans: &mut [Vec<GuiDraw>], loads: &super::super::streaming::Loads, now: Instant) -> ResolvedGuis {
		let (mut textures, mut warnings, failures) = self.collect();
		self.unkept.extend(textures.iter().filter(|(key, _)| renderer.gui_textures.get(key).is_none()).map(|(key, texture)| (*key, texture.clone())));
		let wanted: std::collections::HashSet<GuiKey> = plans.iter().flatten().flat_map(GuiDraw::keys).collect();
		self.unkept.retain(|key, _| wanted.contains(key));
		let mut next = HashMap::new();
		let mut counts = HashMap::new();
		let ordinals: Vec<_> = scene.guis.iter().map(|gui| {
			let count = counts.entry(gui.path.as_str()).or_insert(0);
			*count += 1;
			*count
		}).collect();
		let mut missing = Vec::new();
		let mut behind = 0;
		let mut oldest = Duration::ZERO;
		let mut reused = 0;
		let mut shown = Vec::new();
		for (view, draw) in plans.iter_mut().enumerate().flat_map(|(view, draws)| draws.iter_mut().map(move |draw| (view, draw))) {
			let gui = &scene.guis[draw.gui];
			let mut cold = false;
			for key in draw.keys() {
				if let std::collections::hash_map::Entry::Vacant(entry) = textures.entry(key) {
					if let Some(texture) = renderer.gui_textures.get(&key).or_else(|| self.unkept.get(&key).cloned()) {
						entry.insert(texture);
					} else {
						cold = true;
					}
				}
			}
			if cold {
				behind += 1;
				if self.pending.is_none() {
					missing.push(draw.clone());
				}
			}
			let there = |key: &GuiKey| textures.contains_key(key) || failures.contains_key(key);
			shown.push(draw.keys().all(|key| there(&key)));
			if world_kind(gui).is_none() {
				continue;
			}
			let id = Display {
				path: gui.path.clone(),
				ordinal: ordinals[draw.gui],
				view,
				surface: matches!(gui.kind, GuiKind::Surface(_)),
				clips: draw.key.clips,
			};
			let display = next.entry(id).or_insert_with_key(|id| self.displays.remove(id).unwrap_or_default());
			if !cold {
				let mut picture = Moment::of(draw, gui, now);
				if picture.fill(&textures) {
					display.picture = Some(picture);
				}
				display.request = None;
				display.failed = false;
			} else {
				if self.pending.is_none() {
					display.request = Some(Moment::of(draw, gui, now));
				}
				if let Some(picture) = &display.picture {
					let age = now.duration_since(picture.sampled);
					if !display.failed || age <= MAX_PICTURE_AGE {
						reused += 1;
						oldest = oldest.max(age);
						// Two displays asking for the same new content may
						// have different previous pictures. Keep their real keys.
						picture.put_on(draw, gui, &mut textures);
						*shown.last_mut().expect("pushed above") = true;
					} else {
						display.picture = None;
					}
				}
			}
		}
		self.displays = next;
		if behind != 0 {
			// A cold display is not a failed draw. Leave it out of the
			// geometry and fault report until it has an image or an error.
			let mut shown = shown.into_iter();
			for draws in plans {
				draws.retain(|_| shown.next().expect("one for each draw"));
			}
			loads.defer_capture();
		}
		if !missing.is_empty() {
			let worker = renderer.with_assets(renderer.assets.clone());
			let mut guis = Scene { play: scene.play, ..Scene::default() };
			for draw in &mut missing {
				guis.guis.push(scene.guis[draw.gui].clone());
				draw.gui = guis.guis.len() - 1;
			}
			let (send, receive) = std::sync::mpsc::sync_channel(1);
			let run = move || {
				let draws: Vec<_> = missing.iter().collect();
				let mut warnings = Vec::new();
				let mut failures = HashMap::new();
				let textures = worker.gui_textures_reported(&guis, &draws, &mut warnings, &mut failures);
				let _ = send.send((textures, warnings, failures));
			};
			if let Err(error) = super::super::spawn_gui_work(run) {
				warnings.push(format!("GUI worker: {error}"));
			}
			self.pending = Some(receive);
		}
		if std::env::var_os("R_OBJECT_PROFILE").is_some() {
			eprintln!("profile: GUIs window {behind} updating, {reused} previous, {:.2} ms oldest picture", oldest.as_secs_f64() * 1000.0);
		}
		(textures, warnings, failures)
	}
}

/// What a frame's GUIs need, found before it draws: the textures the GPU cache already holds (kept
/// here, so the cache may let them go meanwhile) and the images, from disk or r-interface, to upload when it
/// draws, each marked whether the GPU cache keeps it (an image other frames draw too); and what went
/// wrong finding them.
#[derive(Default)]
pub struct FrameGuis {
	textures: GuiTextures,
	images: Vec<(GuiKey, Arc<GuiImage>, bool)>,
	skipped: HashMap<GuiKey, String>,
	pub warnings: Vec<String>,
}

impl Renderer {
	/// A GUI's texture, its levels copied by `encoder` from `staged` (its decompressed bytes at `base`):
	/// one a frame gave back when `recycle` (a frame's own image's, given back in turn).
	fn staged_gui(&self, key: &GuiKey, image: &GuiImage, staged: &wgpu::Buffer, base: u64, encoder: &mut wgpu::CommandEncoder, recycle: Option<&Arc<GuiUploads>>) -> Result<GuiTexture> {
		let (width, height) = (image.width, image.height);
		let max_dimension = self.gpu.device.limits().max_texture_dimension_2d;
		if width > max_dimension || height > max_dimension {
			return Err(anyhow::anyhow!("gui: texture size {width}x{height} unsupported"));
		}
		let reused = recycle.and_then(|uploads| uploads.take(width, height, image.levels));
		let raw = match &reused {
			Some((texture, _, _)) => texture.clone(),
			None => self.gpu.device.create_texture(&wgpu::TextureDescriptor {
				label: Some("gui"),
				size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
				mip_level_count: image.levels,
				sample_count: 1,
				dimension: wgpu::TextureDimension::D2,
				format: wgpu::TextureFormat::Rgba8Unorm,
				usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
				view_formats: &[],
			}),
		};
		let (layout, size) = GuiImage::layout(width, height, image.levels);
		for (level, (w, h, row, offset)) in layout.into_iter().enumerate() {
			encoder.copy_buffer_to_texture(
				wgpu::TexelCopyBufferInfo { buffer: staged, layout: wgpu::TexelCopyBufferLayout { offset: base + offset, bytes_per_row: Some(row), rows_per_image: Some(h) } },
				wgpu::TexelCopyTextureInfo { texture: &raw, mip_level: level as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
				wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
			);
		}
		// what its levels hold, rows unpadded
		let bytes = (0..image.levels).map(|level| ((width >> level).max(1) as u64) * ((height >> level).max(1) as u64) * 4).sum::<u64>().min(size);
		let (texture, group) = match reused {
			Some((_, view, group)) => (GpuTexture::whole(raw, view, width, height, [true, false, false], bytes), group),
			None => {
				let view = raw.create_view(&wgpu::TextureViewDescriptor::default());
				let texture = GpuTexture::whole(raw, view, width, height, [true, false, false], bytes);
				let group = self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
					label: Some("gui"),
					layout: &self.guis.layout,
					entries: &[
						wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&texture.view()) },
						wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.guis.sampler) },
					],
				});
				(texture, group)
			}
		};
		let fit = image.fit.unwrap_or_else(|| key.fit());
		Ok(GuiTexture { texture, group, uv: texture_uv(key, &fit, image.image_size()), fit, recycle: recycle.cloned(), frames: image.frames.clone(), letters: image.letters.clone() })
	}

	/// Encodes premultiply passes directly from `atlas` into one [`GuiTexture`] per `(key, (w, h), origin)` cell
	/// (shaders/gui_premultiply.wgsl: bit for bit what [`GuiImage::from_rgba`] makes of r-interface's pixels read back),
	/// with no intermediate full-atlas texture allocation or cell-copy pass.
	fn encode_atlas_cells(&self, encoder: &mut wgpu::CommandEncoder, atlas: &wgpu::Texture, cells: &[AtlasCellSpec<'_>]) -> Result<Vec<GuiTexture>> {
		if cells.is_empty() {
			return Ok(Vec::new());
		}
		let device = &self.gpu.device;
		let max_dimension = device.limits().max_texture_dimension_2d;
		let (atlas_w, atlas_h) = (atlas.width(), atlas.height());
		for &(_, (width, height), at) in cells {
			anyhow::ensure!(width > 0 && height > 0 && width <= max_dimension && height <= max_dimension, "gui: texture size {width}x{height} unsupported");
			anyhow::ensure!(
				u64::from(at[0]) + u64::from(width) <= u64::from(atlas_w)
					&& u64::from(at[1]) + u64::from(height) <= u64::from(atlas_h)
					&& at[0] <= i32::MAX as u32
					&& at[1] <= i32::MAX as u32,
				"a GUI's {width}x{height} at {at:?} outside its {atlas_w}x{atlas_h} atlas"
			);
		}
		let stride = device.limits().min_uniform_buffer_offset_alignment.max(16) as usize;
		let (layout, pipeline, zero_origin) = self.guis.premultiply();
		let single_zero = cells.len() == 1 && cells[0].2 == [0, 0];
		let premul_group_of = |origins: &wgpu::Buffer| {
			let atlas_view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
			device.create_bind_group(&wgpu::BindGroupDescriptor {
				label: Some("gui premultiply"),
				layout,
				entries: &[
					wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&atlas_view) },
					wgpu::BindGroupEntry {
						binding: 1,
						resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
							buffer: origins,
							offset: 0,
							size: std::num::NonZeroU64::new(16),
						}),
					},
				],
			})
		};
		let premul_group = if single_zero {
			let mut cached = self.gui_uploads.premul_atlas.lock();
			if let Some((cached_atlas, group)) = cached.as_ref()
				&& cached_atlas == atlas
			{
				group.clone()
			} else {
				let group = premul_group_of(zero_origin);
				*cached = Some((atlas.clone(), group.clone()));
				group
			}
		} else {
			let mut uniforms = vec![0u8; cells.len() * stride];
			for (index, &(_, _, at)) in cells.iter().enumerate() {
				let data: [i32; 4] = [at[0] as i32, at[1] as i32, 0, 0];
				uniforms[index * stride..index * stride + 16].copy_from_slice(bytemuck::bytes_of(&data));
			}
			let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
				label: Some("gui premultiply cells"),
				contents: &uniforms,
				usage: wgpu::BufferUsages::UNIFORM,
			});
			premul_group_of(&uniform_buf)
		};
		let mut made = Vec::with_capacity(cells.len());
		for (index, &((key, fit), (width, height), _)) in cells.iter().enumerate() {
			let (raw, view, group) = match self.gui_uploads.take_render_target(width, height) {
				Some((raw, view, group)) => (raw, view, group),
				None => {
					let raw = device.create_texture(&wgpu::TextureDescriptor {
						label: Some("gui"),
						size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
						mip_level_count: 1,
						sample_count: 1,
						dimension: wgpu::TextureDimension::D2,
						format: wgpu::TextureFormat::Rgba8Unorm,
						usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
						view_formats: &[],
					});
					let view = raw.create_view(&wgpu::TextureViewDescriptor::default());
					let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
						label: Some("gui"),
						layout: &self.guis.layout,
						entries: &[
							wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
							wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.guis.sampler) },
						],
					});
					(raw, view, group)
				}
			};
			{
				let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
					label: Some("gui premultiply"),
					color_attachments: &[Some(wgpu::RenderPassColorAttachment {
						view: &view,
						depth_slice: None,
						resolve_target: None,
						ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
					})],
					depth_stencil_attachment: None,
					timestamp_writes: None,
					occlusion_query_set: None,
				});
				pass.set_pipeline(pipeline);
				pass.set_bind_group(0, &premul_group, &[if single_zero { 0 } else { (index * stride) as u32 }]);
				pass.draw(0..3, 0..1);
			}
			let texture = GpuTexture::whole(raw, view, width, height, [true, false, false], u64::from(width) * u64::from(height) * 4);
			// (where r-interface laid out its frames: said with its atlas's report, r_interface::render)
			made.push(GuiTexture { texture, group, uv: texture_uv(key, &fit, (width, height)), fit, recycle: Some(self.gui_uploads.clone()), frames: None, letters: None });
		}
		Ok(made)
	}

	/// One [`GuiTexture`] per cell of an atlas, in one queue submission.
	#[doc(hidden)]
	pub fn gui_textures_from_atlas(&self, atlas: &wgpu::Texture, cells: &[AtlasCellSpec<'_>]) -> Result<Vec<GuiTexture>> {
		let mut encoder = self.gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("gui premultiply") });
		let made = self.encode_atlas_cells(&mut encoder, atlas, cells)?;
		self.gpu.submit([encoder.finish()]);
		Ok(made)
	}

	/// The GUI textures of images an in-process r-interface left on the GPU ([`r_interface::AtlasCell`]), in their order: each cell
	/// premultiplied directly from its atlas into a texture of its own (shaders/gui_premultiply.wgsl: bit for bit what
	/// [`GuiImage::from_rgba`] makes of its pixels read back), in one submission; nothing comes back to the CPU.
	#[doc(hidden)]
	pub fn gui_textures_on_gpu<'a>(&self, drawn: impl IntoIterator<Item = ((&'a GuiKey, Fit), &'a r_interface::Image)>) -> Result<Vec<GuiTexture>> {
		let items: Vec<((&'a GuiKey, Fit), &'a r_interface::Image)> = drawn.into_iter().collect();
		if items.is_empty() {
			return Ok(Vec::new());
		}
		// Group cells by their source atlas while preserving the input order in the output.
		let mut groups: Vec<AtlasCellGroup<'a>> = Vec::new();
		for (index, &(key, image)) in items.iter().enumerate() {
			let cell = image.texture.as_ref().ok_or_else(|| anyhow::anyhow!("a GUI image not on the GPU"))?;
			let source = cell.atlas.as_ref();
			let entry = (index, (key, (image.width, image.height), cell.at));
			match groups.iter_mut().find(|(atlas, _)| std::ptr::eq(*atlas, source)) {
				Some((_, list)) => list.push(entry),
				None => groups.push((source, vec![entry])),
			}
		}
		let mut encoder = self.gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("gui premultiply") });
		let mut slots: Vec<Option<GuiTexture>> = (0..items.len()).map(|_| None).collect();
		for (atlas, list) in groups {
			let spec: Vec<AtlasCellSpec<'_>> = list.iter().map(|&(_, cell)| cell).collect();
			let made = self.encode_atlas_cells(&mut encoder, atlas, &spec)?;
			for ((index, _), mut texture) in list.into_iter().zip(made) {
				texture.frames = items[index].1.frames.clone();
				slots[index] = Some(texture);
			}
		}
		self.gpu.submit([encoder.finish()]);
		Ok(slots.into_iter().map(|slot| slot.expect("every cell populated")).collect())
	}

	/// What the GUIs of `frames` (each frame's GUIs in its draws' order) draw with: the textures the GPU
	/// cache holds, else their images from disk (read on every core), else drawn by r-interface. r-interface's batches
	/// are made frame by frame as each frame alone would have made them (one scale each, at most
	/// BATCH_PIXELS; a GUI with the first frame that needs it), so an image comes out of the same atlas
	/// as when every frame asked for its own: r-interface draws a GUI a little differently by what shares its
	/// atlas (render::r_interface). The batches of all the frames are drawn R_INTERFACE_WORKERS at a time, each written
	/// to disk and mip-mapped as it arrives. Roblox's own GUI is drawn in runs of its states, a `clip`'s frames to come with
	/// those missed. An r-interface program is started in `folder` ([`Scene::folder`]). Problems go into `warnings`.
	fn resolve_guis(&self, frames: &[Members], folder: Option<&std::path::Path>, mut clip: Option<&mut ClipGuis>, warnings: &mut Vec<String>, skipped: &mut HashMap<GuiKey, String>) -> (GuiTextures, HashMap<GuiKey, (Arc<GuiImage>, bool)>) {
		let mut textures = HashMap::new();
		let mut images: HashMap<GuiKey, (Arc<GuiImage>, bool)> = HashMap::new();
		let mut seen = std::collections::HashSet::new();
		// (frame, key, GUI, content, snaps) of what the GPU cache misses, in frame order
		let mut missing: Vec<FrameImage> = Vec::new();
		for (frame, members) in frames.iter().enumerate() {
			for &(key, gui, content, snaps) in members {
				if !seen.insert(key) {
					continue;
				}
				match self.gui_textures.get(&key) {
					Some(texture) => {
						textures.insert(key, texture);
					}
					None => match gui.solid.filter(|_| key.inset().is_none() && Arc::ptr_eq(content, &gui.content)) {
						Some(rgba) => {
							if let Ok(mut image) = GuiImage::from_rgba(1, 1, rgba.to_vec()) {
								// (drawn without r-interface: no layout object in it, its frames where they place themselves)
								image.fit = Some(key.fit_reaching(viewport_reach(gui, &key, None))).filter(|fit| *fit != key.fit());
								images.insert(key, (Arc::new(image), true));
							} else {
								missing.push((frame, key, gui, content, snaps));
							}
						}
						None => match clip.as_ref().and_then(|clip| clip.ahead.get(&key)) {
							Some(image) => {
								images.insert(key, (image.clone(), true));
							}
							None => missing.push((frame, key, gui, content, snaps)),
						},
					},
				}
			}
		}
		if missing.is_empty() {
			return (textures, images);
		}
		let r_interface = match r_interface::locate_from(folder) {
			Ok(Some(r_interface)) => r_interface,
			Ok(None) => {
				warnings.push(format!("{} GUIs not drawn: {R_INTERFACE_NOT_FOUND}", missing.len()));
				for (_, key, ..) in &missing {
					skipped.insert(*key, R_INTERFACE_NOT_FOUND.into());
				}
				return (textures, images);
			}
			Err(problem) => {
				warnings.push(format!("GUIs not drawn: {problem}"));
				for (_, key, ..) in &missing {
					skipped.insert(*key, problem.clone());
				}
				return (textures, images);
			}
		};
		let profile = std::env::var_os("R_OBJECT_PROFILE").is_some();
		let started = Instant::now();
		// drawn before, by this or another process, with this r-interface: on disk (marked used, the cache
		// drops the least recently used); not while r-interface is between builds (no fingerprint to file
		// them under)
		let revision = r_interface::revision(&r_interface);
		let folder = images_folder(&revision);
		let guis_dir = crate::output::state_dir().join("guis");
		let directory = guis_dir.join(&folder);
		// (an in-process r-interface's GUIs drawn in memory stay on the GPU: none of them is ever on disk; Roblox's own GUI's and
		// those with local files still go through it)
		let in_memory = r_interface::drawn_in_memory();
		let mut left = if in_memory && missing.iter().all(|(_, _, gui, _, snaps)| snaps.is_empty() && !matches!(gui.kind, GuiKind::Chrome(_))) {
			missing
		} else {
			let from_disk: Vec<Option<GuiImage>> = missing
				.par_iter()
				.map(|(_, key, gui, _, snaps)| {
					if revision == UNBUILT || (in_memory && snaps.is_empty() && !matches!(gui.kind, GuiKind::Chrome(_))) {
						return None;
					}
					let file = directory.join(key.file_name());
					if let Some(image) = std::fs::read(&file).ok().and_then(|bytes| GuiImage::from_file(&bytes)) {
						mark_used(&file);
						return Some(image);
					}
					kept_elsewhere(&folder, &key.file_name(), &file)
				})
				.collect();
			let mut left = Vec::new();
			for ((frame, key, gui, content, snaps), image) in missing.into_iter().zip(from_disk) {
				match image {
					Some(image) => {
						images.insert(key, (Arc::new(image), true));
					}
					None => left.push((frame, key, gui, content, snaps)),
				}
			}
			left
		};
		if profile && !images.is_empty() {
			eprintln!("profile: {} GUI images from disk {:.1} ms", images.len(), started.elapsed().as_secs_f64() * 1000.0);
		}
		// recent failures are not tried again
		{
			let mut failures = self.gui_failures.keys.lock();
			failures.retain(|_, (when, _)| when.elapsed() < crate::testing::kept_for(FAILURE_TTL));
			left.retain(|(_, key, gui, _, _)| match failures.get(key) {
				Some((_, reason)) => {
					warnings.push(format!("{}: not drawn ({reason})", gui.path));
					skipped.insert(*key, format!("r-interface failed: {reason}"));
					false
				}
				None => true,
			});
		}
		if left.is_empty() {
			return (textures, images);
		}
		let r_interface_start = Instant::now();
		let (chromes, left): (Vec<_>, Vec<_>) = left.into_iter().partition(|(_, _, gui, ..)| matches!(gui.kind, GuiKind::Chrome(_)));
		let missing: std::collections::HashSet<GuiKey> = chromes.iter().map(|&(_, key, ..)| key).collect();
		// (a GUI that needed more room than its margins when last drawn starts with it)
		let guesses: HashMap<GuiKey, Fit> = left.iter().map(|(_, key, gui, ..)| (*key, self.gui_reaches.guess(gui, key))).filter(|(key, fit)| *fit != key.fit()).collect();
		let batches = frame_batches(left, &guesses);
		let offline = self.assets.offline();
		let finished: Mutex<Vec<(GuiKey, GuiImage, bool)>> = Mutex::new(Vec::new());
		// (an in-process r-interface's, made on the GPU)
		let finished_on_gpu: Mutex<Vec<(GuiKey, GuiTexture, bool)>> = Mutex::new(Vec::new());
		let problems: Mutex<Vec<String>> = Mutex::new(Vec::new());
		let key_errors: Mutex<Vec<(GuiKey, String)>> = Mutex::new(Vec::new());
		let failed = |key: GuiKey, gui: &Gui, snaps: &[(PathBuf, Option<r_object_assets::FileSnapshot>)], error: &anyhow::Error| {
			let reason = format!("{error:#}");
			problems.lock().push(format!("{}: not drawn ({reason})", gui.path));
			key_errors.lock().push((key, format!("r-interface failed: {reason}")));
			if !self.assets.is_offline_view() && snaps_still_unchanged(snaps) {
				self.gui_failures.keys.lock().insert(key, (Instant::now(), reason));
			}
		};
		// (a clip whose frames miss Roblox's own GUI has the frames to come drawn with it)
		let ahead = clip.as_deref_mut().filter(|_| !missing.is_empty()).map(|clip| ahead(frames, clip.look())).unwrap_or_default();
		// Roblox's own GUI's runs, for what this r-interface shows when (found once for its build)
		let plan = || match r_interface::chrome_timing(&r_interface, &directory, offline) {
			Ok(Some(timing)) => {
				let states = states(frames, &ahead, &missing, |key| self.gui_textures.get(key).is_some() || (revision != UNBUILT && directory.join(key.file_name()).is_file()));
				(jobs(states, timing), timing)
			}
			// (an r-interface without it: the picture is as without)
			Ok(None) => {
				let reason = r_interface::old_r_interface_chrome(&r_interface);
				key_errors.lock().extend(missing.iter().map(|key| (*key, reason.clone())));
				problems.lock().push(reason);
				Default::default()
			}
			Err(error) => {
				for (_, key, gui, _, snaps) in &chromes {
					failed(*key, gui, snaps, &error);
				}
				Default::default()
			}
		};
		let planned: std::sync::OnceLock<(Vec<ChromeJob>, crate::scene::chrome::Timing)> = std::sync::OnceLock::new();
		let next = [(); 2].map(|_| std::sync::atomic::AtomicUsize::new(0));
		let room = clip.as_deref().map(|clip| &clip.room);
		// images as r-interface drew them, made ready for the GPU and written to the disk cache on every core (an image whose local
		// inputs moved between key-stamp and read is drawn once without writing to disk, store, or the GPU cache); those of
		// Roblox's own GUI while the clip has room for them there
		let finish = |drawn: Vec<(GuiKey, Fit, &Gui, r_interface::Image)>, mut found: Vec<String>, chrome: bool| {
			let finishing = Instant::now();
			// an in-process r-interface's images left on the GPU become textures there (kept on disk by no other process)
			let (on_gpu, drawn): (Vec<_>, Vec<_>) = drawn.into_iter().partition(|(.., piece)| piece.texture.is_some());
			if !on_gpu.is_empty() {
				match self.gui_textures_on_gpu(on_gpu.iter().map(|(key, fit, _, piece)| ((key, *fit), piece))) {
					Ok(textures) => finished_on_gpu.lock().extend(on_gpu.iter().zip(textures).map(|((key, .., piece), texture)| (*key, texture, piece.stable))),
					Err(error) => {
						for (key, _, gui, _) in &on_gpu {
							problems.lock().push(format!("{}: making its GUI texture: {error:#}", gui.path));
							key_errors.lock().push((*key, format!("texture on the GPU failed: {error:#}")));
						}
					}
				}
			}
			let (made_ns, written_ns) = (std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0));
			let count = drawn.len();
			// r-interface may have rebuilt itself for these: its images go with its new build's (a folder that may not be there yet)
			let revision = r_interface::revision(&r_interface);
			let directory = guis_dir.join(images_folder(&revision));
			if !drawn.is_empty() && let Err(error) = std::fs::create_dir_all(&directory) {
				found.push(format!("caching GUI textures in {}: {error}", directory.display()));
			}
			let done: Vec<(GuiKey, GuiImage, bool, Option<String>)> = drawn
				.into_par_iter()
				.filter_map(|(key, fit, gui, piece)| {
					let stable = piece.stable;
					let making = Instant::now();
					let (made, letters) = match piece.letters {
						Some(sheet) => (GuiImage::from_rgba(sheet.width, sheet.height, sheet.rgba), Some(Arc::new(sheet.letters))),
						None => (GuiImage::from_rgba(piece.width, piece.height, piece.rgba), None),
					};
					made_ns.fetch_add(making.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
					match made {
						Ok(mut image) => {
							image.fit = (fit != key.fit()).then_some(fit);
							image.frames = piece.frames;
							image.letters = letters;
							let writing = Instant::now();
							let file = directory.join(key.file_name());
							let bytes = image.file_bytes();
							let room = room.filter(|_| chrome).is_none_or(|room| room.take(bytes.len() as u64));
							let written = if !stable || !room || revision == UNBUILT { Ok(()) } else { crate::output::write_atomic(&file, &bytes).inspect(|_| publish(&images_folder(&revision), &file)) };
							written_ns.fetch_add(writing.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
							let problem = written.err().map(|error| format!("{}: caching its GUI texture: {error:#}", gui.path));
							Some((key, image, stable, problem))
						}
						Err(error) => {
							let reason = format!("texture encode failed: {error:#}");
							problems.lock().push(format!("{}: encoding its GUI texture: {error:#}", gui.path));
							key_errors.lock().push((key, reason));
							None
						}
					}
				})
				.collect();
			let mut finished = finished.lock();
			for (key, image, stable, problem) in done {
				found.extend(problem);
				finished.push((key, image, stable));
			}
			problems.lock().extend(found);
			if profile {
				let ms = |ns: &std::sync::atomic::AtomicU64| ns.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1e6;
				eprintln!("profile: GUI finish of {count} images and {} on the GPU {:.1} ms (made {:.1}, kept on disk {:.1})", on_gpu.len(), finishing.elapsed().as_secs_f64() * 1000.0, ms(&made_ns), ms(&written_ns));
			}
		};
		let draw_chrome = |job: &ChromeJob, timing: crate::scene::chrome::Timing| {
			let chrome = |state: &ChromeState| match &state.gui.kind {
				GuiKind::Chrome(chrome) => (chrome.device.name(), chrome.drawn_by(timing)),
				_ => Default::default(),
			};
			if let Some((fixture, frames)) = &job.run {
				let first = &job.states[0].0;
				let wanted: Vec<u32> = job.states.iter().map(|(_, frame)| *frame).collect();
				let run = r_interface::ChromeRun { fixture: fixture.as_bytes(), canvas: first.key.canvas(), scale: first.key.scale(), device: chrome(first).0, frames: *frames, wanted: &wanted };
				match r_interface::render_chrome_run(&r_interface, &run, &directory, offline) {
					Ok((pieces, report)) => return finish(job.states.iter().zip(pieces).map(|((state, _), piece)| (state.key, state.key.fit(), state.gui, piece)).collect(), report.warnings, true),
					// each state by its own run then, as without runs
					Err(error) if profile => eprintln!("profile: r-interface chrome run failed ({error:#}): its states one by one"),
					Err(_) => {}
				}
			}
			for (state, _) in job.states.iter().filter(|(state, _)| state.wanted) {
				let (device, fixture) = chrome(state);
				let request = r_interface::Chrome { fixture: fixture.as_bytes(), canvas: state.key.canvas(), scale: state.key.scale(), device };
				match r_interface::render_chrome(&r_interface, &request, &directory, offline) {
					Ok((image, report)) => finish(vec![(state.key, state.key.fit(), state.gui, image)], report.warnings, true),
					Err(error) => failed(state.key, state.gui, &[], &error),
				}
			}
		};
		// images drawn, made ready for the GPU
		let keep = |images: Vec<(GuiKey, Fit, &Gui, r_interface::Image)>, warnings: Vec<String>| {
			if !images.is_empty() {
				finish(images, warnings, false);
			} else if !warnings.is_empty() {
				problems.lock().extend(warnings);
			}
		};
		// one atlas, kept; what reached past the room it had comes back, with the fit it needs and the image it has, unless
		// this is its `last` try
		let draw_one = |scales: BatchScales, members: &Members, fits: &HashMap<GuiKey, Fit>, last: bool| -> Result<HashMap<GuiKey, (Fit, r_interface::Image)>> {
			let mut short = HashMap::new();
			if profile {
				let line = format!("profile: GUI atlas of {}", members.iter().map(|(key, gui, ..)| format!("{} {:?} at {}", gui.path, key.canvas(), key.scale())).collect::<Vec<_>>().join(", "));
				eprintln!("{line}");
			}
			let drawn_with: Vec<Fit> = members.iter().map(|(key, ..)| fits.get(key).copied().unwrap_or_else(|| key.fit())).collect();
			let requests: Vec<r_interface::Request> = members
				.iter()
				.zip(&drawn_with)
				.map(|((key, gui, content, snaps), fit)| {
					let dom = (key.inset().is_none() && Arc::ptr_eq(content, &gui.content)).then(|| gui.dom.clone()).flatten();
					// (the GUI's own content numbers its frames; what draws over one numbers none)
					let frames = if Arc::ptr_eq(content, &gui.content) { gui.viewports.len() } else { 0 };
					r_interface::Request { content: laid_out(key, content), dom, canvas: key.canvas(), margins: fit.margins, z_index_behavior: gui.z_index_behavior, local_snaps: (*snaps).clone(), world: world_kind(gui), frames, letters: Arc::ptr_eq(content, &gui.content) && letters_apart(gui, key, fit) }
				})
				.collect();
			let (pieces, report) = r_interface::render(&r_interface, &requests, scales.0, scales.1, &directory, offline)?;
			let mut drawn = Vec::new();
			let reaches = report.reaches.into_iter().chain(std::iter::repeat(None));
			let laid = report.frames.into_iter().chain(std::iter::repeat(None));
			for (((((key, gui, ..), mut piece), fit), reach), frames) in members.iter().zip(pieces).zip(&drawn_with).zip(reaches).zip(laid) {
				// (where r-interface laid out its ViewportFrames goes with the image their backgrounds are in)
				piece.frames = frames.clone();
				// what its content needs: the key's own fit from an r-interface that does not say
				let wanted = reach.map_or_else(
					|| key.fit(),
					|reach| {
						let framed = viewport_reach(gui, key, frames.as_deref());
						let reach: [f32; 4] = std::array::from_fn(|side| reach[side].max(framed[side]));
						let wanted = key.fit_reaching(reach);
						self.gui_reaches.note(gui, wanted != key.fit(), reach);
						wanted
					},
				);
				match piece {
					piece if !last && !fit.holds(&wanted) => {
						short.insert(*key, (wanted, piece));
					}
					// (cut to what it needs: an image's size follows its content, not what was guessed)
					piece if fit.holds(&wanted) && *fit != wanted => drawn.push((*key, wanted, *gui, piece.cut(fit, &wanted, key.canvas()))),
					piece => drawn.push((*key, *fit, *gui, piece)),
				}
			}
			keep(drawn, report.warnings);
			Ok(short)
		};
		let draw_atlas = |(scales, members, _): &(BatchScales, Members, u64)| {
			// (a guess r-interface cannot draw is dropped: each GUI's own fit then)
			let guessed = members.iter().any(|(key, ..)| guesses.contains_key(key));
			let own = HashMap::new();
			let mut first = (&guesses, draw_one(*scales, members, &guesses, false).map(|short| vec![short]));
			if guessed && first.1.is_err() {
				members.iter().for_each(|(_, gui, ..)| self.gui_reaches.note(gui, false, [0.0; 4]));
				let batches = frame_batches(members.iter().map(|&(key, gui, content, snaps)| (0, key, gui, content, snaps)).collect(), &own);
				first = (&own, batches.iter().map(|(scales, members, _)| draw_one(*scales, members, &own, false)).collect());
			}
			let (had, short) = match first {
				(had, Ok(short)) => (had, short),
				(_, Err(error)) => {
					for (key, gui, _, snaps) in members {
						failed(*key, gui, snaps, &error);
					}
					return;
				}
			};
			let mut short: HashMap<GuiKey, (Fit, r_interface::Image)> = short.into_iter().flatten().collect();
			if short.is_empty() {
				return;
			}
			let again = members.iter().filter(|(key, ..)| short.contains_key(key)).map(|&(key, gui, content, snaps)| (0, key, gui, content, snaps)).collect();
			let wanted: HashMap<GuiKey, Fit> = short.iter().map(|(key, (fit, _))| (*key, *fit)).collect();
			for (scales, members, _) in frame_batches(again, &wanted) {
				// (one r-interface cannot draw so keeps the image it has, cut at its margins as before)
				if let Err(error) = draw_one(scales, &members, &wanted, true) {
					let paths = members.iter().map(|(_, gui, ..)| gui.path.as_str()).collect::<Vec<_>>().join(", ");
					members.iter().for_each(|(_, gui, ..)| self.gui_reaches.note(gui, false, [0.0; 4]));
					let first = members.iter().filter_map(|(key, gui, ..)| Some((*key, had.get(key).copied().unwrap_or_else(|| key.fit()), *gui, short.remove(key)?.1))).collect();
					keep(first, vec![format!("{paths}: content far past its GUI's canvas is cut ({error:#})")]);
				}
			}
		};
		let take = |from: usize| next[from].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
		let draw_chromes = || {
			while let Some((jobs, timing)) = planned.get()
				&& let Some(job) = jobs.get(take(0))
			{
				draw_chrome(job, *timing);
			}
		};
		// (one atlas and none of Roblox's own GUI, or an in-process r-interface whose GPU and engine caches
		// are thread-local on this thread: draw all batches on this thread so multi-atlas frames never spin up
		// cold scoped worker threads)
		if missing.is_empty() && (batches.len() == 1 || in_memory) {
			for batch in &batches {
				draw_atlas(batch);
			}
		} else {
			std::thread::scope(|scope| {
				let mut workers = R_INTERFACE_WORKERS;
				if !missing.is_empty() {
					workers -= 1;
					scope.spawn(|| {
						let jobs = planned.get_or_init(plan).0.len();
						for _ in 1..R_INTERFACE_WORKERS.min(jobs) {
							scope.spawn(draw_chromes);
						}
						draw_chromes();
					});
				}
				if in_memory {
					for batch in &batches {
						draw_atlas(batch);
					}
				} else {
					for _ in 0..workers.min(batches.len()) {
						scope.spawn(|| {
							while let Some(batch) = batches.get(take(1)) {
								draw_atlas(batch);
							}
						});
					}
				}
			});
		}
		let chromes = planned.into_inner().unwrap_or_default().0;
		let calls = chromes.len() + batches.len();
		// (what every call reports, such as an r-interface without an option, once)
		for problem in problems.into_inner() {
			if !warnings.contains(&problem) {
				warnings.push(problem);
			}
		}
		for (key, reason) in key_errors.into_inner() {
			skipped.entry(key).or_insert(reason);
		}
		let finished = finished.into_inner();
		let finished_on_gpu = finished_on_gpu.into_inner();
		let drawn = finished.len() + finished_on_gpu.len();
		let to_come: std::collections::HashSet<GuiKey> = chromes.iter().flat_map(|job| &job.states).map(|(state, _)| state.key).collect();
		if let Some(clip) = clip.as_deref_mut().filter(|_| !to_come.is_empty()) {
			clip.ahead.clear();
		}
		for (key, image, stable) in finished {
			let image = Arc::new(image);
			if let Some(clip) = clip.as_deref_mut().filter(|_| to_come.contains(&key)) {
				clip.ahead.insert(key, image.clone());
			}
			images.insert(key, (image, stable));
		}
		// (a stable one kept in the GPU cache, as an image uploaded is)
		for (key, texture, stable) in finished_on_gpu {
			self.keep_made_gui(key, texture, stable, &mut textures, warnings, skipped);
		}
		let pruning = Instant::now();
		if !in_memory {
			prune_disk_cache(&guis_dir.join(images_folder(&r_interface::revision(&r_interface))));
		}
		if profile {
			eprintln!("profile: GUI prune {:.1} ms", pruning.elapsed().as_secs_f64() * 1000.0);
			eprintln!("profile: {drawn} GUI images from r-interface in {calls} calls {:.1} ms", r_interface_start.elapsed().as_secs_f64() * 1000.0);
		}
		(textures, images)
	}

	/// Uploads GUI images, decoded on every core, adding their textures to `textures`: into the GPU
	/// cache those marked so (each once, however many renders ask for it), the rest for the render that
	/// asks alone.
	#[doc(hidden)]
	pub fn upload_guis(&self, images: Vec<(GuiKey, Arc<GuiImage>, bool)>, textures: &mut GuiTextures, warnings: &mut Vec<String>, skipped: &mut HashMap<GuiKey, String>) {
		let mut wanted = Vec::new();
		for (key, image, cached) in images {
			match self.gui_textures.get(&key).filter(|_| cached) {
				Some(texture) => {
					textures.insert(key, texture);
				}
				None => wanted.push((key, image, cached)),
			}
		}
		if wanted.is_empty() {
			return;
		}
		// one staging buffer for them all, every image's pieces decompressed into their places on every
		// core; then one submission copies them into their textures
		let device = &self.gpu.device;
		let mut offsets = Vec::with_capacity(wanted.len());
		let mut total = 0u64;
		for (_, image, _) in &wanted {
			offsets.push(total);
			total += image.size().next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
		}
		// Fast path for tiny GUI textures (e.g. 1x1 synthetic solid fills): write straight via
		// queue.write_texture so they never stall waiting for the multi-megabyte staging buffer's
		// previous GPU fence or submit an extra empty command encoder.
		if total <= 65_536 {
			let max_dimension = device.limits().max_texture_dimension_2d;
			let mut made = Vec::with_capacity(wanted.len());
			for (key, image, cached) in wanted {
				let (width, height) = (image.width, image.height);
				if width > max_dimension || height > max_dimension {
					warnings.push(format!("GUI texture: gui: texture size {width}x{height} unsupported"));
					skipped.entry(key).or_insert_with(|| format!("texture upload failed: gui: texture size {width}x{height} unsupported"));
					continue;
				}
				let size = image.size() as usize;
				let mut bytes = vec![0u8; size];
				let mut ok = true;
				for (piece, start) in image.pieces() {
					let length = GUI_CHUNK.min(size - start);
					if let Err(error) = GuiImage::unpack(piece, &mut bytes[start..start + length]) {
						warnings.push(format!("GUI texture: {error:#}"));
						skipped.entry(key).or_insert_with(|| format!("texture upload failed: {error:#}"));
						ok = false;
						break;
					}
				}
				if !ok {
					continue;
				}
				let recycle = (!cached).then_some(&self.gui_uploads);
				let reused = recycle.and_then(|uploads| uploads.take(width, height, image.levels));
				let raw = match &reused {
					Some((texture, _, _)) => texture.clone(),
					None => device.create_texture(&wgpu::TextureDescriptor {
						label: Some("gui"),
						size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
						mip_level_count: image.levels,
						sample_count: 1,
						dimension: wgpu::TextureDimension::D2,
						format: wgpu::TextureFormat::Rgba8Unorm,
						usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
						view_formats: &[],
					}),
				};
				let (layout, layout_size) = GuiImage::layout(width, height, image.levels);
				for (level, (w, h, row, offset)) in layout.into_iter().enumerate() {
					let start = offset as usize;
					let end = (start + row as usize * h as usize).min(bytes.len());
					self.gpu.write_texture(
						wgpu::TexelCopyTextureInfo { texture: &raw, mip_level: level as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
						&bytes[start..end],
						wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) },
						wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
					);
				}
				let tex_bytes = (0..image.levels).map(|level| ((width >> level).max(1) as u64) * ((height >> level).max(1) as u64) * 4).sum::<u64>().min(layout_size);
				let (texture, group) = match reused {
					Some((_, view, group)) => (GpuTexture::whole(raw, view, width, height, [true, false, false], tex_bytes), group),
					None => {
						let view = raw.create_view(&wgpu::TextureViewDescriptor::default());
						let texture = GpuTexture::whole(raw, view, width, height, [true, false, false], tex_bytes);
						let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
							label: Some("gui"),
							layout: &self.guis.layout,
							entries: &[
								wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&texture.view()) },
								wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.guis.sampler) },
							],
						});
						(texture, group)
					}
				};
				let fit = image.fit.unwrap_or_else(|| key.fit());
				made.push((key, cached, GuiTexture { texture, group, uv: texture_uv(&key, &fit, image.image_size()), fit, recycle: recycle.cloned(), frames: image.frames.clone(), letters: image.letters.clone() }));
			}
			for (key, cached, texture) in made {
				self.keep_made_gui(key, texture, cached, textures, warnings, skipped);
			}
			return;
		}
		// the next of the two staging buffers kept between frames, mapped again once its last copies are
		// done (made larger when this frame's images need more); another upload using them meanwhile
		// (two clips with GUIs) takes a buffer of its own
		let mut pair = self.gui_uploads.staging.try_lock();
		let mut slot_used = None;
		let staging = match pair.as_deref_mut() {
			Some(pair) => {
				let slot = pair.turn % pair.buffers.len();
				pair.turn = pair.turn.wrapping_add(1);
				slot_used = Some(slot);
				pair.used = Some(Instant::now());
				match pair.buffers[slot].take().filter(|(buffer, _)| buffer.size() >= total.max(4)) {
					Some((buffer, copied)) => {
						let (sender, mapped) = std::sync::mpsc::channel();
						buffer.slice(..).map_async(wgpu::MapMode::Write, move |result| {
							let _ = sender.send(result);
						});
						match self.gpu.wait_mapped(copied, &mapped) {
							Ok(Ok(())) => buffer,
							_ => device.create_buffer(&wgpu::BufferDescriptor { label: Some("gui staging"), size: total.max(4).next_power_of_two(), usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: true }),
						}
					}
					None => device.create_buffer(&wgpu::BufferDescriptor { label: Some("gui staging"), size: total.max(4).next_power_of_two(), usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: true }),
				}
			}
			None => device.create_buffer(&wgpu::BufferDescriptor { label: Some("gui staging"), size: total.max(4), usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: true }),
		};
		let unpacked: Vec<Result<()>> = {
			let mut mapped = staging.slice(..total.max(4)).get_mapped_range_mut();
			// every piece's place: the mapped bytes split in order
			let mut places: Vec<(usize, &[u8], &mut [u8])> = Vec::new();
			let mut rest: &mut [u8] = &mut mapped[..];
			let mut at = 0u64;
			for (index, ((_, image, _), offset)) in wanted.iter().zip(&offsets).enumerate() {
				let skip = (offset - at) as usize;
				rest = &mut std::mem::take(&mut rest)[skip..];
				at = *offset;
				let size = image.size() as usize;
				let (mut target, after) = std::mem::take(&mut rest).split_at_mut(size);
				rest = after;
				at += size as u64;
				for (piece, start) in image.pieces() {
					let length = GUI_CHUNK.min(size - start);
					let (place, more) = std::mem::take(&mut target).split_at_mut(length);
					target = more;
					places.push((index, piece, place));
				}
			}
			let failed: Vec<(usize, anyhow::Error)> = if crate::par::spread(places.len(), 4) {
				places.into_par_iter().filter_map(|(index, piece, place)| GuiImage::unpack(piece, place).err().map(|error| (index, error))).collect()
			} else {
				places.into_iter().filter_map(|(index, piece, place)| GuiImage::unpack(piece, place).err().map(|error| (index, error))).collect()
			};
			let mut results: Vec<Result<()>> = (0..wanted.len()).map(|_| Ok(())).collect();
			for (index, error) in failed {
				results[index] = Err(error);
			}
			results
		};
		staging.unmap();
		let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("gui uploads") });
		let mut made = Vec::new();
		for (((key, image, cached), offset), unpacked) in wanted.into_iter().zip(offsets).zip(unpacked) {
			// a frame's own image's texture goes back to the uploads after its frame (the GPU cache's stay)
			let recycle = (!cached).then_some(&self.gui_uploads);
			match unpacked.and_then(|()| self.staged_gui(&key, &image, &staging, offset, &mut encoder, recycle)) {
				Ok(texture) => made.push((key, cached, texture)),
				Err(error) => {
					warnings.push(format!("GUI texture: {error:#}"));
					skipped.entry(key).or_insert_with(|| format!("texture upload failed: {error:#}"));
				}
			}
		}
		let copied = self.gpu.submit([encoder.finish()]);
		// the staging buffer back in its place, mapped again once these copies are done
		if let (Some(pair), Some(slot)) = (pair.as_deref_mut(), slot_used) {
			pair.buffers[slot] = Some((staging, copied));
		}
		drop(pair);
		// into the GPU cache only once their copies are submitted: another render may draw with what it
		// finds there (one that got there first is kept)
		for (key, cached, texture) in made {
			self.keep_made_gui(key, texture, cached, textures, warnings, skipped);
		}
	}

	/// Adds a texture made to `textures`: the GPU cache's when `cached`, else this render's alone.
	fn keep_made_gui(&self, key: GuiKey, texture: GuiTexture, cached: bool, textures: &mut GuiTextures, warnings: &mut Vec<String>, skipped: &mut HashMap<GuiKey, String>) {
		match if cached { self.gui_textures.get_or_load(&key, || Ok(texture)) } else { Ok(Arc::new(texture)) } {
			Ok(texture) => {
				textures.insert(key, texture);
			}
			Err(error) => {
				warnings.push(format!("GUI texture: {error:#}"));
				skipped.entry(key).or_insert_with(|| format!("texture upload failed: {error:#}"));
			}
		}
	}

	/// The textures `draws` need: from memory, from disk, else drawn by r-interface. Problems go into
	/// `warnings`, and per-key failure reasons into `skipped`.
	#[doc(hidden)]
	pub fn gui_textures_reported(&self, scene: &Scene, draws: &[&GuiDraw], warnings: &mut Vec<String>, skipped: &mut HashMap<GuiKey, String>) -> GuiTextures {
		let (mut textures, images) = self.resolve_guis(&[wanted(scene, draws)], scene.folder.as_deref(), None, warnings, skipped);
		// a still's stable images are kept: the render after the service's prefetch finds them in the GPU cache
		self.upload_guis(images.into_iter().map(|(key, (image, stable))| (key, image, stable)).collect(), &mut textures, warnings, skipped);
		textures
	}

	/// Loads (or has r-interface draw) every GUI texture `views` of `scene` need, so the render that follows
	/// finds them cached; the render service does this before taking a GPU slot. Returns the warnings.
	pub fn prefetch_guis(&self, scene: &Scene, views: &[ViewRequest]) -> Vec<String> {
		let mut warnings = Vec::new();
		if !drawn(scene) {
			return warnings;
		}
		let bounds = self.framing_bounds(scene);
		let plans: Vec<Vec<GuiDraw>> = views.iter().map(|view| plan(scene, &view.camera.place(bounds, view.width.max(1), view.height.max(1)), view)).collect();
		let draws: Vec<&GuiDraw> = plans.iter().flatten().collect();
		let mut skipped = HashMap::new();
		self.gui_textures_reported(scene, &draws, &mut warnings, &mut skipped);
		warnings
	}

	/// The GUIs of many frames, each a scene and the view drawing it, found together: one set of r-interface
	/// calls for every GUI image they miss (an animated GUI is a new image every frame: 13 telegraphs
	/// cost two r-interface calls a frame), before any of them takes a GPU slot. One [`FrameGuis`] per frame, the problems
	/// in the first's.
	pub fn resolve_frame_guis(&self, frames: &[(&Scene, &ViewRequest)]) -> Vec<FrameGuis> {
		self.resolve_clip_guis(frames, None)
	}

	/// [`Renderer::resolve_frame_guis`] of some of a clip's frames, Roblox's own GUI of the frames to come drawn with
	/// theirs.
	#[doc(hidden)]
	pub fn resolve_clip_guis(&self, frames: &[(&Scene, &ViewRequest)], clip: Option<&mut ClipGuis>) -> Vec<FrameGuis> {
		let plans: Vec<Vec<GuiDraw>> = frames
			.par_iter()
			.map(|(scene, view)| {
				if !drawn(scene) {
					return Vec::new();
				}
				let (width, height) = (view.width.max(1), view.height.max(1));
				// an orbit with its target and distance fixed (a clip's) is placed without the scene's bounds
				let bounds = match view.camera {
					super::super::camera::CameraSpec::Orbit { distance: Some(_), target: Some(_), .. } | super::super::camera::CameraSpec::LookAt { .. } | super::super::camera::CameraSpec::CFrame { .. } | super::super::camera::CameraSpec::Instance(_) => None,
					_ => self.framing_bounds(scene),
				};
				plan(scene, &view.camera.place(bounds, width, height), view)
			})
			.collect();
		let wanted: Vec<Members> = frames.iter().zip(&plans).map(|((scene, _), plan)| wanted(scene, &plan.iter().collect::<Vec<_>>())).collect();
		let mut warnings = Vec::new();
		let mut skipped = HashMap::new();
		let (textures, images) = if wanted.iter().all(Vec::is_empty) { Default::default() } else { self.resolve_guis(&wanted, frames.first().and_then(|(scene, _)| scene.folder.as_deref()), clip, &mut warnings, &mut skipped) };
		// the GPU cache keeps an image other frames of these draw too; an animated GUI's image, a
		// frame's own, leaves the GPU once its frame has drawn
		let mut frames_drawing: HashMap<GuiKey, usize> = HashMap::new();
		for plan in &plans {
			let keys: std::collections::HashSet<GuiKey> = plan.iter().flat_map(GuiDraw::keys).collect();
			for key in keys {
				*frames_drawing.entry(key).or_default() += 1;
			}
		}
		let mut resolved: Vec<FrameGuis> = plans
			.iter()
			.map(|plan| {
				let mut frame = FrameGuis::default();
				for key in plan.iter().flat_map(GuiDraw::keys) {
					if let Some(texture) = textures.get(&key) {
						frame.textures.insert(key, texture.clone());
					} else if let Some((image, stable)) = images.get(&key)
						&& !frame.images.iter().any(|(kept, _, _)| *kept == key)
					{
						frame.images.push((key, image.clone(), *stable && frames_drawing.get(&key).is_some_and(|&frames| frames > 1)));
					} else if let Some(reason) = skipped.get(&key) {
						frame.skipped.entry(key).or_insert_with(|| reason.clone());
					}
				}
				frame
			})
			.collect();
		if let Some(first) = resolved.first_mut() {
			first.warnings = warnings;
		}
		resolved
	}

	/// A frame's GUI images uploaded (into the GPU cache, each once), with the textures it already had:
	/// what its render draws with ([`Renderer::submit_video_with`]). Problems go into `warnings`.
	pub fn upload_frame_guis(&self, guis: FrameGuis, warnings: &mut Vec<String>) -> GuiTextures {
		self.upload_frame_guis_reported(guis, warnings).0
	}

	#[doc(hidden)]
	pub fn upload_frame_guis_reported(&self, guis: FrameGuis, warnings: &mut Vec<String>) -> (GuiTextures, HashMap<GuiKey, String>) {
		let FrameGuis { mut textures, images, mut skipped, warnings: found } = guis;
		warnings.extend(found);
		self.upload_guis(images, &mut textures, warnings, &mut skipped);
		(textures, skipped)
	}

	/// The worlds a view's GUIs show (scene::guis::Viewport), by the draw's index: a window's drawn by
	/// this view's camera, at the view's size, transparent where it draws nothing; each framed
	/// ViewportFrame's by its own camera, at the size the view shows it. Problems go into `warnings`.
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn render_worlds(&self, scene: &Scene, draws: &[GuiDraw], textures: &HashMap<GuiKey, Arc<GuiTexture>>, request: &ViewRequest, bounds: Option<(Vec3, Vec3)>, clip: Option<&super::super::ClipKept>, warnings: &mut Vec<String>) -> HashMap<usize, Worlds> {
		let mut worlds: HashMap<usize, Worlds> = HashMap::new();
		let world_clip = |key: String| clip.map(|clip| self.world_clip(clip, key));
		for (index, draw) in draws.iter().enumerate() {
			let Some(gui) = scene.guis.get(draw.gui) else {
				continue;
			};
			// (the image the frames' backgrounds are drawn in: where r-interface laid them out)
			let texture = textures.get(&draw.key).map(Arc::as_ref);
			for (at, framed) in draw.framed.iter().enumerate() {
				let Some(viewport) = gui.viewports.get(framed.viewport) else {
					continue;
				};
				let frame = match &viewport.kind {
					ViewportKind::Window => continue,
					ViewportKind::Framed(frame) => frame,
					ViewportKind::Shape(_) => {
						worlds.entry(index).or_default().pictures.push(Picture { texture: None, view: self.guis.blank.clone(), framed: at, image: None });
						continue;
					}
					ViewportKind::Image(image) => {
						match self.effect_image(&image.image, super::super::TextureUse::Color) {
							Ok(image) => worlds.entry(index).or_default().pictures.push(Picture { texture: None, view: image.view(), framed: at, image: Some(image) }),
							// (one a window is still loading comes with a later frame)
							Err(error) if error.is::<super::super::streaming::Pending>() => {}
							Err(error) => warnings.push(format!("{}: an image not drawn ({error:#})", gui.path)),
						}
						continue;
					}
				};
				let Some(place) = framed.place(draw, viewport, texture) else {
					continue;
				};
				let picture = ViewRequest {
					width: place.size.0,
					height: place.size.1,
					camera: frame.instance.map_or(super::super::camera::CameraSpec::CFrame { components: frame.camera, fov: frame.fov, near: None }, super::super::camera::CameraSpec::Instance),
					background: super::super::Background::Transparent,
					msaa: request.msaa,
					supersample: 1,
					bloom: false,
					ids: false,
					layers: false,
					layers_only: false,
					gui_scale: None,
					linear_scale: None,
					texture: true,
					opaque_share: false,
					// a ViewportFrame's world at full detail (not measured)
					lod: None,
					quality: None,
				};
				let sub_clip = world_clip(format!("{}#f{at}", gui.path));
				match self.render_viewport(&viewport.scene, &picture, sub_clip.as_deref()) {
					Ok((mut images, stats)) => {
						warnings.extend(stats.warnings);
						if let Some(texture) = images.pop().and_then(|image| image.texture) {
							let view = texture.create_view(&Default::default());
							worlds.entry(index).or_default().pictures.push(Picture { texture: Some(texture), view, framed: at, image: None });
						}
					}
					Err(error) => warnings.push(format!("{}: a ViewportFrame's world not drawn ({error:#})", gui.path)),
				}
			}
			let windows = gui.viewports.iter().filter(|viewport| viewport.kind == ViewportKind::Window).count();
			let (Some(at), GuiKind::Surface(_)) = (gui.viewports.iter().position(|viewport| viewport.kind == ViewportKind::Window), &gui.kind) else {
				continue;
			};
			let viewport = &gui.viewports[at];
			if draw.overlay {
				warnings.push(format!("{}: an AlwaysOnTop window (its world not drawn)", gui.path));
				continue;
			}
			if windows > 1 {
				warnings.push(format!("{}: {windows} window ViewportFrames (the first drawn)", gui.path));
			}
			let (width, height) = (request.width.max(1), request.height.max(1));
			let camera = request.camera.place(bounds, width, height);
			let window = ViewRequest {
				width,
				height,
				camera: camera.spec(),
				background: super::super::Background::Transparent,
				msaa: request.msaa,
				supersample: 1,
				bloom: false,
				ids: false,
				layers: false,
				layers_only: false,
				// A window uses the parent camera and its full output grid. A framed
				// ViewportFrame above has its own grid in logical pixels.
				gui_scale: request.gui_scale,
				linear_scale: None,
				texture: true,
				opaque_share: true,
				// a ViewportFrame's world at full detail (not measured)
				lod: None,
				quality: None,
			};
			// R_OBJECT_WINDOWS_DEBUG=<dir>: each window's world as an image too
			if let Some(directory) = std::env::var_os("R_OBJECT_WINDOWS_DEBUG") {
				let readback = ViewRequest { texture: false, ..window.clone() };
				if let Ok((images, _)) = self.render(&viewport.scene, std::slice::from_ref(&readback))
					&& let Some(image) = images.first()
				{
					let name = gui.path.replace(['.', '/', '\\', ' ', '"', '[', ']'], "_");
					let _ = crate::output::write_png(&std::path::Path::new(&directory).join(format!("{name}.png")), image.width, image.height, &image.rgba, true);
				}
			}
			let sub_clip = world_clip(format!("{}#w", gui.path));
			match self.render_viewport(&viewport.scene, &window, sub_clip.as_deref()) {
				Ok((mut images, stats)) => {
					warnings.extend(stats.warnings);
					if let Some(image) = images.pop()
						&& let Some(texture) = image.texture
					{
						let view = texture.create_view(&Default::default());
						let share_view = image.opaque_share.as_ref().map(|share| share.create_view(&Default::default()));
						// (in the rect r-interface drew the frame's background in, as a framed one)
						let (placed, canvas) = (viewport.placed(draw.key.inner(), draw.number(at).and_then(|number| laid(textures.get(&draw.key).map(Arc::as_ref), number))), draw.key.canvas());
						worlds.entry(index).or_default().window = Some(Window { texture, view, share: image.opaque_share, share_view, rect: placed.fractions(canvas), tint: viewport.tint, corner: viewport.corner(placed, canvas) });
					}
				}
				Err(error) => warnings.push(format!("{}: its window's world not drawn ({error:#})", gui.path)),
			}
		}
		worlds
	}

	/// A view's GUI quads with their textures (draws without a texture are left out), and the worlds they
	/// show ([`Renderer::render_worlds`], by the draw's index).
	pub(crate) fn gui_geometry(&self, scene: &Scene, draws: &[GuiDraw], textures: &HashMap<GuiKey, Arc<GuiTexture>>, worlds: &HashMap<usize, Worlds>, lease: &super::super::reuse::Lease) -> ViewGuis {
		let mut vertices = Vec::new();
		let mut out = Vec::new();
		for (index, draw) in draws.iter().enumerate() {
			let Some(texture) = textures.get(&draw.key) else {
				continue;
			};
			// Only an image at the glyph scale still holds the original glyph texels.
			// A window can be showing a previous image while today's panel is drawn.
			let mut params = draw.params;
			if draw.key.glyph_scale() == Some(texture.fit.scale)
				&& let Some(gui) = scene.guis.get(draw.gui)
				&& draw.key.content == gui.content_hash
			{
				params[3] = match gui.text {
					Some(TextPanel::Solid) => 1.0,
					Some(TextPanel::Clear) => 2.0,
					None => 0.0,
				};
			}
			let quad = |texture: &GuiTexture, vertices: &mut Vec<GuiVertex>| {
				let [u, v] = texture.uv;
				let uvs = [[0.0, 0.0], [u, 0.0], [0.0, v], [u, v]];
				let corners = draw.corners_for(&texture.fit);
				let vertex = |index: usize| GuiVertex { position: corners[index].into(), uv: uvs[index], normal: draw.normal.into(), params };
				let start = vertices.len() as u32;
				vertices.extend_from_slice(&[vertex(0), vertex(2), vertex(1), vertex(1), vertex(2), vertex(3)]);
				start..vertices.len() as u32
			};
			let own = match &texture.letters {
				Some(letters) => letter_quads(draw, texture, letters, params, &mut vertices),
				None => quad(texture, &mut vertices),
			};
			// a quad for an image or a shape drawn apart: over `extent` of the canvas (canvas fractions), what draws over it read as
			// `letters` says (gui.wgsl `gui_letters`)
			let layer = |place: &QuadPlace, extent: [f32; 4], letters: f32, vertices: &mut Vec<GuiVertex>| {
				let [left, top, right, bottom] = place.rect(extent);
				let uvs = [[left, top], [right, top], [left, bottom], [right, bottom]];
				let corners = draw.corners_in(extent);
				let vertex = |index: usize| GuiVertex { position: corners[index].into(), uv: uvs[index], normal: draw.normal.into(), params: [params[0], params[1], params[2], letters] };
				let start = vertices.len() as u32;
				vertices.extend_from_slice(&[vertex(0), vertex(2), vertex(1), vertex(1), vertex(2), vertex(3)]);
				start..vertices.len() as u32
			};
			let place = QuadPlace::of(draw, texture);
			let world_group = |label: &str, uniform: &WindowUniform, view: &wgpu::TextureView, share: Option<&wgpu::TextureView>, sampler: &wgpu::Sampler| {
				let buffer = lease.buffer("gui window", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(uniform));
				self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
					label: Some(label),
					layout: &self.guis.window_layout,
					entries: &[
						wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
						wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
						wgpu::BindGroupEntry { binding: 2, resource: buffer.as_entire_binding() },
						wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(share.unwrap_or(&self.guis.blank)) },
					],
				})
			};
			let shown = worlds.get(&index);
			let text_stroke = scene.guis.get(draw.gui).and_then(|gui| gui.text_stroke);
			let window = shown.and_then(|worlds| worlds.window.as_ref()).map(|window| {
				let uniform = WindowUniform { rect: place.rect(window.rect), tint: window.tint, corner: place.corner(window.corner), ..Default::default() };
				world_group("gui window", &uniform, &window.view, window.share_view.as_ref(), &self.guis.window_sampler)
			});
			// (a GUI with a stroke of its own to draw holds letters alone, no window)
			let window = window.or_else(|| {
				let uniform = WindowUniform { text_stroke: text_stroke?, ..Default::default() };
				Some(world_group("gui letters", &uniform, &self.guis.blank, None, &self.guis.window_sampler))
			});
			// each framed ViewportFrame's picture with what draws over it, in the order the GUI draws them
			let (mut layers, mut under) = (Vec::new(), 0);
			for picture in shown.map(|worlds| worlds.pictures.as_slice()).unwrap_or_default() {
				let framed = &draw.framed[picture.framed];
				let Some((gui, viewport)) = scene.guis.get(draw.gui).and_then(|gui| Some((gui, gui.viewports.get(framed.viewport)?))) else {
					continue;
				};
				// (where render_worlds drew its picture for: the rect of its background in the GUI's image)
				let mut edges = None;
				let (placed, mode, sampler) = match (&viewport.kind, &picture.image) {
					(ViewportKind::Shape(shape), _) => {
						let (placed, of) = framed.place_shape(draw, viewport, shape, texture).unzip();
						edges = of;
						(placed, 3.0, &self.guis.window_sampler)
					}
					(ViewportKind::Image(image), Some(own)) => {
						let repeated = matches!(image.fit, crate::scene::guis::ImageFit::Tile(_)) && image.part.is_none();
						(framed.place_image(draw, viewport, image, texture, [own.width as f32, own.height as f32]), 2.0, &self.guis.image_samplers[usize::from(image.pixelated) * 2 + usize::from(repeated)])
					}
					_ => (framed.place(draw, viewport, Some(texture.as_ref())), 1.0, &self.guis.window_sampler),
				};
				let Some(placed) = placed else {
					continue;
				};
				// what draws over it: its own image (a missing one, r-interface having failed, as nothing), on a quad of its own when
				// that image holds the canvas otherwise than the GUI's
				let over = framed.over.and_then(|key| textures.get(&key)).cloned();
				let (place, range) = match over.as_ref().filter(|over| over.fit != texture.fit) {
					Some(over) => (QuadPlace::of(draw, over), quad(over, &mut vertices)),
					None => (QuadPlace::of(draw, texture), own.clone()),
				};
				// An unturned image, or a background without a stroke, is its rect: a quad of that alone, whose edges the GPU covers samples by
				// as it does the edges of the part it lies on. Tested by the shader instead, one that ends where its part does left some of the
				// part's samples to the part: a dark line along a turned board (scene board world-text board-tilted-60).
				let whole = !viewport.has_world() && viewport.rotation == 0.0 && edges.is_none_or(|edges| edges.reach == 0.0);
				let range = if viewport.has_world() {
					range
				} else {
					// (what it covers may lie past the images' margins, which hold what r-interface draws alone)
					let canvas = draw.key.canvas();
					let extent = if whole {
						let clipped = |edge: f32| if draw.key.clips { edge.clamp(0.0, 1.0) } else { edge };
						placed.rect.map(clipped)
					} else if draw.key.clips {
						place.extent
					} else {
						edges.map_or(place.extent, |edges| union(place.extent, turned_box(placed.rect, viewport.rotation, edges.past(), canvas)))
					};
					let letters = if viewport.over_text() && draw.key.glyph_scale().is_some_and(|scale| over.as_ref().is_some_and(|over| over.fit.scale == scale)) { 2.0 } else { 0.0 };
					layer(&place, extent, letters, &mut vertices)
				};
				let mut corner = place.corner(placed.corner);
				// its Rotation, and the quad's pixels per uv across over down (it turns in the canvas's pixels)
				corner[2] = viewport.rotation.to_radians();
				corner[3] = place.pixels_across_over_down(draw.key.canvas());
				let mut uniform = WindowUniform { rect: place.rect(placed.rect), tint: viewport.tint, plane: [placed.plane[0], placed.plane[1], placed.plane[2], 0.0], mode: [mode, 0.0, 0.0, 0.0], corner, image: placed.uv, ..Default::default() };
				uniform.mode[3] = f32::from(u8::from(whole));
				let grid = draw.key.glyph_scale().unwrap_or(texture.fit.scale);
				uniform.clip = place.rect(viewport.clip(draw.key.inner(), draw.key.canvas(), grid));
				if let Some((gradient, steps)) = viewport.gradient().map(crate::scene::guis::Gradient::drawn) {
					(uniform.mode[1], uniform.mode[2]) = (gradient.colors.len() as f32, gradient.transparency.len() as f32);
					uniform.plane[3] = steps;
					for (slot, (time, color)) in uniform.colors.iter_mut().zip(&gradient.colors) {
						*slot = [*time, color[0], color[1], color[2]];
					}
					for (slot, (time, value)) in uniform.transparency.iter_mut().zip(&gradient.transparency) {
						*slot = [*time, *value, 0.0, 0.0];
					}
				}
				uniform.text_stroke = text_stroke.unwrap_or_default();
				if let (Some(edges), ViewportKind::Shape(shape)) = (edges, &viewport.kind) {
					// (in the quad's uv down, a GUI pixel being `unit` of it)
					let unit = place.rect([0.0, 0.0, 1.0, 1.0 / draw.key.canvas()[1]]);
					let unit = unit[3] - unit[1];
					uniform.image = [edges.rim, edges.reach, edges.round, edges.margin].map(|measure| measure * unit);
					if let Some(stroke) = &shape.stroke {
						uniform.colors[0] = [stroke.opacity, stroke.color[0], stroke.color[1], stroke.color[2]];
					}
				}
				under += usize::from(framed.viewport < gui.under);
				layers.push((over, world_group("gui framed", &uniform, &picture.view, None, sampler), range));
			}
			out.push(ViewGui { texture: texture.clone(), window, layers, under, vertices: own, center: draw.center, sort_offset: draw.sort_offset, overlay: draw.overlay, screen: draw.screen });
		}
		let buffer = (!vertices.is_empty()).then(|| lease.buffer("guis", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&vertices)));
		ViewGuis { buffer, draws: out }
	}

	/// Draws one GUI of `view` into the scene pass (the frame bind group is set).
	pub(crate) fn draw_gui(&self, pass: &mut wgpu::RenderPass<'_>, view: &ViewGuis, draw: &ViewGui, samples: u32) {
		let Some(buffer) = &view.buffer else {
			return;
		};
		pass.set_pipeline(self.guis.scene(samples));
		pass.set_vertex_buffer(0, buffer.slice(..));
		self.draw_layers(pass, &draw.layers[..draw.under]);
		pass.set_bind_group(1, &draw.texture.group, &[]);
		pass.set_bind_group(2, draw.window.as_ref().unwrap_or(&self.guis.no_window), &[]);
		pass.draw(draw.vertices.clone(), 0..1);
		self.draw_layers(pass, &draw.layers[draw.under..]);
	}

	/// Layers of a GUI draw, each over what is drawn of it so far.
	fn draw_layers(&self, pass: &mut wgpu::RenderPass<'_>, layers: &[GuiLayer]) {
		for (over, picture, vertices) in layers {
			pass.set_bind_group(1, over.as_ref().map_or(&self.guis.no_texture, |over| &over.group), &[]);
			pass.set_bind_group(2, picture, &[]);
			pass.draw(vertices.clone(), 0..1);
		}
	}

	/// Draws the AlwaysOnTop GUIs and ScreenGuis of `view` into a pooled premultiplied RGBA8 overlay
	/// texture (`None` without such GUIs).
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn encode_gui_overlay_texture(&self, encoder: &mut wgpu::CommandEncoder, lease: &super::super::reuse::Lease, prepared: &Prepared, view: &ViewGuis, camera: &Camera, width: u32, height: u32, profile: &super::super::profile::Profile) -> Option<wgpu::Texture> {
		let buffer = view.buffer.as_ref()?;
		let mut overlays: Vec<&ViewGui> = view.draws.iter().filter(|draw| draw.overlay).collect();
		if overlays.is_empty() {
			return None;
		}
		overlays.sort_by(|a, b| {
			overlay_order((a.screen, camera.depth(a.center)), (b.screen, camera.depth(b.center)))
				.then_with(|| a.sort_offset.total_cmp(&b.sort_offset))
		});
		let frame = self.frame_uniform(Some(camera), width, height, 0);
		let frame_buffer = lease.buffer("gui overlay frame", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&frame));
		let frame_group = self.frame_bind_group(prepared, &frame_buffer, &self.no_light_bindings(prepared), self.plain_frame_views());
		let texture = lease.scratch(&wgpu::TextureDescriptor {
			label: Some("gui overlay"),
			size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: OUTPUT_FORMAT,
			usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
			view_formats: &[],
		});
		{
			let target = texture.create_view(&Default::default());
			let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
				label: Some("gui overlay"),
				color_attachments: &[Some(wgpu::RenderPassColorAttachment {
					view: &target,
					depth_slice: None,
					resolve_target: None,
					ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
				})],
				depth_stencil_attachment: None,
				timestamp_writes: profile.pass("gui overlay"),
				occlusion_query_set: None,
			});
			pass.set_pipeline(self.guis.overlay());
			pass.set_bind_group(0, &frame_group, &[]);
			pass.set_vertex_buffer(0, buffer.slice(..));
			for draw in overlays {
				self.draw_layers(&mut pass, &draw.layers[..draw.under]);
				pass.set_bind_group(1, &draw.texture.group, &[]);
				pass.set_bind_group(2, draw.window.as_ref().unwrap_or(&self.guis.no_window), &[]);
				pass.draw(draw.vertices.clone(), 0..1);
				self.draw_layers(&mut pass, &draw.layers[draw.under..]);
			}
		}
		Some(texture)
	}

	/// Encodes the AlwaysOnTop GUIs and ScreenGuis of `view` into a layer of their own (premultiplied,
	/// the image's size, [`overlay_order`]) and its copy into a readback buffer: [`composite_overlays`]
	/// lays it over the finished image after the Highlights. `None` without such GUIs.
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn encode_gui_overlays(&self, encoder: &mut wgpu::CommandEncoder, lease: &super::super::reuse::Lease, prepared: &Prepared, view: &ViewGuis, camera: &Camera, width: u32, height: u32, profile: &super::super::profile::Profile) -> Option<Readback> {
		let texture = self.encode_gui_overlay_texture(encoder, lease, prepared, view, camera, width, height, profile)?;
		let bytes_per_row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
		let readback = Readback {
			buffer: self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
				label: Some("gui overlay"),
				size: bytes_per_row as u64 * height as u64,
				usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
				mapped_at_creation: false,
			}),
			bytes_per_row,
		};
		copy_out(encoder, &texture, &readback, width, height);
		Some(readback)
	}

	/// Composites the AlwaysOnTop GUIs and ScreenGuis of `view` directly onto `base_view` on the GPU
	/// into a pooled `OUTPUT_FORMAT` texture (matching [`composite_overlays`] bit for bit), used when
	/// no CPU Highlight composite runs between the scene and the overlay layer. Returns `None` when
	/// `view` has no overlays.
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn composite_gui_overlays_gpu(
		&self,
		encoder: &mut wgpu::CommandEncoder,
		lease: &super::super::reuse::Lease,
		prepared: &Prepared,
		view: &ViewGuis,
		camera: &Camera,
		base_view: &wgpu::TextureView,
		width: u32,
		height: u32,
		profile: &super::super::profile::Profile,
	) -> Option<(wgpu::Texture, wgpu::TextureView)> {
		let overlay = self.encode_gui_overlay_texture(encoder, lease, prepared, view, camera, width, height, profile)?;
		let out = lease.scratch(&wgpu::TextureDescriptor {
			label: Some("output with gui overlay"),
			size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: OUTPUT_FORMAT,
			usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
			view_formats: &[],
		});
		let out_view = out.create_view(&Default::default());
		self.composite_overlay_layer(encoder, base_view, &overlay, &out_view, profile);
		Some((out, out_view))
	}

	/// Lays `overlay` ([`Renderer::encode_gui_overlay_texture`]'s layer) over the image `base_view` shows into `out_view`, on
	/// the GPU (matching [`composite_overlays`] bit for bit).
	#[doc(hidden)]
	pub fn composite_overlay_layer(&self, encoder: &mut wgpu::CommandEncoder, base_view: &wgpu::TextureView, overlay: &wgpu::Texture, out_view: &wgpu::TextureView, profile: &super::super::profile::Profile) {
		let overlay_view = overlay.create_view(&Default::default());
		let group = self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("gui composite"),
			layout: &self.guis.composite_layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(base_view) },
				wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&overlay_view) },
			],
		});
		{
			let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
				label: Some("gui composite"),
				color_attachments: &[Some(wgpu::RenderPassColorAttachment {
					view: out_view,
					depth_slice: None,
					resolve_target: None,
					ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
				})],
				depth_stencil_attachment: None,
				timestamp_writes: profile.pass("gui composite"),
				occlusion_query_set: None,
			});
			pass.set_pipeline(self.guis.composite());
			pass.set_bind_group(0, &group, &[]);
			pass.draw(0..3, 0..1);
		}
	}
}
