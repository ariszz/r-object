	use super::*;
	use crate::render::fixture_state::offline_renderer;

	fn curved_beam() -> Beam {
		let at = |x: f32| glam::Affine3A::from_translation(Vec3::new(x, 8.2, 0.0));
		Beam {
			path: "Beam".into(),
			referent: rbx_dom_weak::types::Ref::none(),
			attachment0: at(-12.0),
			attachment1: at(-2.0),
			color: vec![(0.0, Vec3::new(1.0, 0.78, 0.24)), (1.0, Vec3::new(1.0, 0.78, 0.24))],
			transparency: vec![(0.0, 0.5, 0.0), (1.0, 0.5, 0.0)],
			brightness: 1.0,
			light_emission: 0.0,
			light_influence: 0.0,
			texture: None,
			texture_length: 1.0,
			texture_mode: 0,
			texture_speed: 0.0,
			texture_offset: 0.0,
			width0: 1.0,
			width1: 1.0,
			curve_size0: 3.0,
			curve_size1: -3.0,
			segments: 20,
			face_camera: true,
			z_offset: 0.0,
		}
	}

	#[test]
	fn curved_face_camera_rows_share_one_width_direction() {
		let mut beam = curved_beam();
		beam.attachment0 = glam::Affine3A::from_translation(Vec3::new(-1.0, 0.0, 0.0));
		beam.attachment1 = glam::Affine3A::from_translation(Vec3::new(1.0, 2.0, 0.0));
		beam.width1 = 2.0;
		for z in [-6.0f32, 6.0] {
			let eye = Vec3::new(0.0, 1.0, z);
			let expected = Vec3::new(-z, z, 0.0).normalize();
			let mut vertices = Vec::new();
			triangles(&beam, eye, Vec3::Z, &mut vertices);
			assert_eq!(vertices.len(), beam.segments as usize * 6);
			for quad in vertices.chunks_exact(6) {
				for (a, b) in [(0, 1), (5, 2)] {
					let across = Vec3::from(quad[a].position) - Vec3::from(quad[b].position);
					assert!(across.normalize().distance(expected) < 1e-5);
				}
			}
		}
	}

	#[test]
	fn an_end_on_face_camera_curve_uses_the_local_side_even_after_cancellation() {
		let mut beam = curved_beam();
		let eye = Vec3::new(3.0, 5.0, 7.0);
		let start = -eye / 4_194_304.0;
		beam.attachment0 = glam::Affine3A::from_translation(start);
		beam.attachment1 = glam::Affine3A::from_translation(eye * 0.25);
		let mut vertices = Vec::new();
		triangles(&beam, eye, Vec3::Z, &mut vertices);
		let across = Vec3::from(vertices[0].position) - Vec3::from(vertices[1].position);
		assert!(across.distance((eye - start).cross(Vec3::X).normalize()) < 1e-5);
	}

	#[test]
	fn cached_face_camera_rows_follow_the_eye_and_scroll_across_frames() {
		let mut beam = curved_beam();
		beam.attachment0 = glam::Affine3A::from_rotation_z(std::f32::consts::FRAC_PI_2);
		beam.attachment1 = glam::Affine3A::from_translation(Vec3::X * 4.0);
		beam.width1 = 2.0;
		beam.z_offset = 0.25;
		let key = beam_curve_hash(&beam, beam.segments);
		let curve = build_cached_beam_curve(&beam, beam.segments as usize);
		for (eye, offset) in [(Vec3::Z * 8.0, 0.0), (Vec3::NEG_Z * 8.0, 0.25), (Vec3::Y * 8.0, 0.75)] {
			beam.texture_offset = offset;
			assert_eq!(beam_curve_hash(&beam, beam.segments), key);
			let back = eye.normalize();
			let mut vertices = Vec::new();
			triangles(&beam, eye, back, &mut vertices);
			let mut side = face_camera_side(&beam, eye, curve.y0);
			assert_eq!(curve.rows.len(), vertices.len() / 6 + 1);
			for (i, row) in curve.rows.iter().enumerate() {
				let dir = side(row.point, row.tangent);
				assert!(dir.distance(back.cross(Vec3::X)) < 1e-5);
				let [a, b] = if i == 0 { [0, 1] } else { [i * 6 - 1, i * 6 - 4] };
				for (index, sign, v) in [(a, 1.0, 0.0), (b, -1.0, row.q)] {
					let vertex = vertices[index];
					let pos = row.point + dir * (sign * row.half_width) + back * beam.z_offset;
					assert_eq!(Vec3::from(vertex.position), pos);
					assert_eq!(vertex.uvq, [(row.u_base - offset) * row.q, v, row.q]);
				}
			}
		}
		beam.attachment1.translation.y = 1.0;
		assert_ne!(beam_curve_hash(&beam, beam.segments), key);
	}

	#[test]
	fn face_camera_texture_side_is_continuous_through_zero_curvature() {
		let mut beam = curved_beam();
		beam.attachment0 = glam::Affine3A::IDENTITY;
		beam.attachment1 = glam::Affine3A::from_translation(Vec3::Y * 3.0);
		beam.curve_size1 = 0.0;
		for bend in [-0.0001, 0.0, 0.0001] {
			beam.curve_size0 = bend;
			let mut vertices = Vec::new();
			triangles(&beam, Vec3::Z * 6.0, Vec3::Z, &mut vertices);
			for quad in vertices.chunks_exact(6) {
				let across = Vec3::from(quad[0].position) - Vec3::from(quad[1].position);
				assert!(across.distance(Vec3::NEG_X) < 1e-5);
				assert_eq!(quad[0].uvq[1], 0.0);
			}
		}
	}

	#[test]
	fn folded_and_stationary_beam_rows_keep_their_axis_after_translation() {
		for start in [Vec3::new(-12.0, 8.2, 0.0), Vec3::splat(1_000_000.0)] {
			let end = start + 3.0 * Vec3::Y;
			let fold = [start, end, end, start];
			let flat_ends = [start, start, end, end];
			assert_eq!(row_tangent(fold, 10, 20), Vec3::NEG_Y);
			assert_eq!(row_tangent(flat_ends, 0, 20), Vec3::Y);
			assert_eq!(row_tangent(flat_ends, 20, 20), Vec3::Y);
			let mut beam = curved_beam();
			beam.attachment0.translation = start.into();
			beam.attachment1 = beam.attachment0;
			let cached = build_cached_beam_curve(&beam, 20);
			// the curve goes out along X and back; the rows nearest its turn are left out (ROW_GAP), those that stay keep the axis
			assert_eq!(row_tangent([start, start + 3.0 * Vec3::X, start + 3.0 * Vec3::X, start], 10, 20), Vec3::NEG_X);
			assert!(cached.rows.len() > 10 && cached.rows.iter().all(|row| row.tangent.abs().distance(Vec3::X) < 1e-6));
		}
	}

	#[test]
	fn a_closed_face_camera_curve_keeps_its_local_width() {
		let mut beam = curved_beam();
		beam.attachment1 = beam.attachment0;
		let eye = Vec3::new(0.0, 6.0, 18.0);
		let mut vertices = Vec::new();
		triangles(&beam, eye, Vec3::Z, &mut vertices);
		// two of the 20 segments' rows lie nearer than ROW_GAP to the row before the turn
		assert_eq!(vertices.len(), (beam.segments as usize - 2) * 6);
		let start = Vec3::from(beam.attachment0.translation);
		let expected = (eye - start).cross(Vec3::X).normalize();
		for quad in vertices.chunks_exact(6) {
			let side = Vec3::from(quad[0].position) - Vec3::from(quad[1].position);
			assert!(side.distance(expected) < 1e-5);
		}
	}

	/// A FaceCamera beam whose curve doubles back past Attachment1 (CurveSize0 3, CurveSize1 -3: the second
	/// control point a stud past the end) keeps each row's sides where the row before had them, so no quad
	/// twists at the fold (studio-public-api 3d-draw/beams-particles/2026-12-16-175757-c46e4e: Studio's fold
	/// is a clean edge, where r-object's bow tie left a 3-layer sliver at its top and a notch at its bottom).
	#[test]
	fn face_camera_beams_do_not_twist_where_the_curve_doubles_back() {
		let beam = curved_beam();
		let mut out = Vec::new();
		triangles(&beam, Vec3::new(0.0, 6.0, 18.0), Vec3::Z, &mut out);
		// one of the 20 segments' rows lies nearer than ROW_GAP to the row before the turn
		assert_eq!(out.len(), 19 * 6);
		let position = |vertex: &BeamVertex| Vec3::from(vertex.position);
		let middles: Vec<f32> = out.chunks(6).map(|quad| (position(&quad[0]) + position(&quad[1])).x * 0.5).collect();
		// the curve does turn back before its end
		assert!(middles.windows(2).any(|pair| pair[1] < pair[0]), "{middles:?}");
		for (index, quad) in out.chunks(6).enumerate() {
			// [a, b, d, a, d, c]: a and b one row's sides, c and d the next row's
			let (a, b, d, c) = (position(&quad[0]), position(&quad[1]), position(&quad[2]), position(&quad[5]));
			assert!((a - b).dot(c - d) > 0.0, "quad {index} twists: {a} {b} / {c} {d}");
		}
	}

	#[test]
	fn sequences_lose_corners_between_samples() {
		// a transparency spike down to 0 at 0.5 (1 at 0.45 and 0.55), between the samples at 15 / 31
		// and 16 / 31: Studio tops out at 0.318 (beam-sequence)
		let spike = |t: f32| ((t - 0.5).abs() * 20.0).min(1.0);
		let samples: Vec<f32> = (0..SEQUENCE_SAMPLES).map(|k| spike(k as f32 / (SEQUENCE_SAMPLES - 1) as f32)).collect();
		let lerp = |a: f32, b: f32, w: f32| a + (b - a) * w;
		let tip = resampled(&samples, 0.5, lerp);
		assert!((tip - 0.3226).abs() < 1e-3, "{tip}");
		assert_eq!(resampled(&samples, 0.0, lerp), 1.0);
		assert_eq!(resampled(&samples, 1.0, lerp), 1.0);
	}

	/// Where the ribbon of a beam that turns back on itself ends (the effects probe's folds): a line of 20 segments from -3 to 3
	/// studs, CurveSize -4 and 1, or 0 and -2, at several scales. Its fifth row, or its nineteenth, is the furthest out.
	#[test]
	fn a_beam_leaves_out_rows_nearer_than_a_twentieth_of_a_stud() {
		let furthest = |curve: [f32; 2], scale: f32, face_camera: bool| {
			let at = |x: f32| glam::Affine3A::from_translation(Vec3::new(x * scale, 0.0, 0.0));
			let beam = Beam { attachment0: at(-3.0), attachment1: at(3.0), curve_size0: curve[0] * scale, curve_size1: curve[1] * scale, segments: 20, width0: 0.4, width1: 0.4, face_camera, ..curved_beam() };
			let cached = build_cached_beam_curve(&beam, 20);
			let mut out = Vec::new();
			triangles(&beam, Vec3::new(0.0, 0.0, 30.0), Vec3::Z, &mut out);
			let reach = |values: &mut dyn Iterator<Item = f32>| values.fold(0.0f32, |far, x| if x.abs() > far.abs() { x } else { far });
			let drawn = reach(&mut out.iter().map(|vertex| vertex.position[0]));
			assert!((drawn - reach(&mut cached.rows.iter().map(|row| row.point.x))).abs() < 1e-3, "both ways of building it have the same rows");
			drawn / scale
		};
		for face_camera in [false, true] {
			for scale in [1.0, 2.0, 3.0] {
				assert!((furthest([-4.0, 1.0], scale, face_camera) + 3.9934).abs() < 1e-3, "{scale}: the row before the turn");
			}
			for scale in [4.0, 6.0, 16.0] {
				assert!((furthest([-4.0, 1.0], scale, face_camera) + 4.008).abs() < 1e-3, "{scale}: the turn");
			}
			for scale in [0.5, 1.0, 1.5] {
				assert!((furthest([0.0, -2.0], scale, face_camera) - 3.2858).abs() < 1e-3, "{scale}: the row before the turn");
			}
			for scale in [2.0, 4.0, 8.0] {
				assert!((furthest([0.0, -2.0], scale, face_camera) - 3.318).abs() < 1e-3, "{scale}: the turn");
			}
		}
	}

	/// beams/color-gradient on the board: red to green to blue over ten segments. What Roblox's pixels ask of each vertex, in 255ths.
	#[test]
	fn a_beams_colours_are_cut_to_whole_255ths() {
		let color = vec![(0.0, Vec3::X), (0.5, Vec3::Y), (1.0, Vec3::Z)];
		let levels = |beam: &Beam| -> Vec<[u32; 4]> {
			let curve = build_cached_beam_curve(beam, 10);
			curve.rows.iter().map(|row| row.color.map(|channel| (channel * 255.0).round() as u32)).collect()
		};
		let shown = levels(&Beam { color, transparency: vec![(0.0, 0.0, 0.0), (1.0, 0.0, 0.0)], curve_size0: 0.0, curve_size1: 0.0, ..curved_beam() });
		let red = [255, 204, 153, 102, 51, 4, 0, 0, 0, 0, 0];
		let green = [0, 50, 101, 152, 203, 246, 204, 153, 102, 51, 0];
		let blue = [0, 0, 0, 0, 0, 4, 50, 101, 152, 203, 254];
		for (index, vertex) in shown.iter().enumerate() {
			assert_eq!(*vertex, [red[index], green[index], blue[index], 255], "vertex {index}");
		}
		// one colour all along keeps itself where it is a whole 255th
		let flat = Beam { color: vec![(0.0, Vec3::new(0.2, 0.6, 128.0 / 255.0)), (1.0, Vec3::new(0.2, 0.6, 128.0 / 255.0))], transparency: vec![(0.0, 0.52, 0.0), (1.0, 0.52, 0.0)], curve_size0: 0.0, curve_size1: 0.0, ..curved_beam() };
		assert!(levels(&flat).iter().all(|vertex| *vertex == [51, 153, 128, 122]), "{:?}", levels(&flat));
	}

	/// A Roblox client tests a beam against the view where it stands, before its ZOffset (`fixtures/draw-order.luau`
	/// "zoff" in a client: of three red beams 1.5 long at ZOffset -24 and -20, the one in view 8 studs out draws 32 out,
	/// one past the view's side 8 out and one 4 studs behind the eye, which the offset would bring into view, draw
	/// nothing).
	#[test]
	fn a_beam_out_of_view_where_it_stands_is_not_drawn_for_its_zoffset() {
		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Color3, ColorSequence, ColorSequenceKeypoint};
		let (_state, renderer) = offline_renderer("beam-view");
		const SIZE: (u32, u32) = (160, 120);
		let spec = CameraSpec::LookAt { eye: [0.0, 0.0, 0.0], target: [0.0, 0.0, 1.0], fov: 50.0 };
		let project = spec.place(None, SIZE.0, SIZE.1).view_projection(SIZE.0 as f32 / SIZE.1 as f32);
		// (where the beam's middle stands, its ZOffset)
		let beams = [(Vec3::new(3.0, 1.0, 8.0), -24.0), (Vec3::new(7.25, -1.0, 8.0), -24.0), (Vec3::new(0.0, -1.0, -4.0), -20.0)];
		let mut model = ModelBuilder::new("Beams");
		let red = Color3::new(1.0, 0.0, 0.0);
		for (middle, z_offset) in beams {
			let holder = model.part(&PartSpec { name: "Holder".into(), cframe: glam::Affine3A::from_translation(middle), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
			let end = |x: f32| InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(glam::Affine3A::from_translation(Vec3::new(x, 0.0, 0.0))));
			let (a, b) = (model.child(holder, end(-0.75)), model.child(holder, end(0.75)));
			model.child(
				holder,
				InstanceBuilder::new("Beam")
					.with_property("Attachment0", a)
					.with_property("Attachment1", b)
					.with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, red), ColorSequenceKeypoint::new(1.0, red)] })
					.with_property("FaceCamera", true)
					.with_property("Segments", 1i32)
					.with_property("LightInfluence", 0.0f32)
					.with_property("ZOffset", z_offset),
			);
		}
		let scene = crate::scene::extract::extract(&model.into_document());
		let view = ViewRequest { width: SIZE.0, height: SIZE.1, camera: spec.clone(), background: Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };
		let (images, _) = renderer.render(&scene, &[view]).unwrap();
		// each beam's middle where its offset puts it: 24 or 20 studs further along the view
		let red_at = |(middle, z_offset): (Vec3, f32)| {
			let clip = project * (middle - Vec3::Z * z_offset).extend(1.0);
			let (column, row) = (((clip.x / clip.w * 0.5 + 0.5) * SIZE.0 as f32) as usize, ((0.5 - clip.y / clip.w * 0.5) * SIZE.1 as f32) as usize);
			let pixel = &images[0].rgba[(row * SIZE.0 as usize + column) * 4..][..3];
			pixel[0] > 120 && pixel[1] < 60
		};
		assert!(red_at(beams[0]), "the beam in view, drawn where its offset puts it");
		assert!(!red_at(beams[1]), "the beam past the view's side where it stands");
		assert!(!red_at(beams[2]), "the beam behind the eye where it stands");
	}

	#[test]
	fn far_beams_lose_segments() {
		// beam-lod-edges: the last distance each count kept 2 segments at and the first it had one
		let eye = Vec3::ZERO;
		let at = |distance: f32| Vec3::new(0.0, 0.0, distance);
		for (segments, kept, lost) in [(2, 199.2, 202.1), (3, 465.0, 470.0), (4, 596.7, 603.3), (5, 676.7, 683.3)] {
			assert_eq!(lod_segments(segments, at(kept), at(10.0), eye), 2, "Segments {segments} at {kept}");
			assert_eq!(lod_segments(segments, at(10.0), at(lost), eye), 1, "Segments {segments} at {lost}");
		}
		// a tenth of them however far
		assert_eq!(lod_segments(20, at(2000.0), at(2000.0), eye), 2);
		assert_eq!(lod_segments(18, at(2000.0), at(2000.0), eye), 1);
		assert_eq!(lod_segments(10, at(150.0), at(190.0), eye), 10);
	}
