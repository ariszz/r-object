	use super::{Canvas, Composite, Fill, Layout, Sheet, Source, draw};

	/// A quad of two triangles over a 6 x 4 canvas, y up, uv over the whole source.
	fn quad() -> Sheet {
		Sheet { positions: vec![[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]], uvs: vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]], triangles: vec![[0, 1, 2], [0, 2, 3]] }
	}

	#[test]
	fn covers_each_pixel_once() {
		// a half-transparent layer: a pixel drawn twice (the shared diagonal) would reach alpha 0.75
		let source = Source { width: 1, height: 1, pixels: vec![255, 0, 0, 128] };
		let mut canvas = Canvas::new(6, 4);
		draw(&mut canvas, &quad(), 4.0, [1.0; 2], &Fill::Image(&source, [1.0; 3]));
		for pixel in &canvas.pixels {
			assert!((pixel[3] - 128.0 / 255.0).abs() < 1e-5, "{pixel:?}");
		}
	}

	#[test]
	fn image_orientation() {
		// the source's top row lands at the canvas's top (positions y up, uv v down)
		let source = Source { width: 1, height: 2, pixels: vec![255, 0, 0, 255, 0, 0, 255, 255] };
		let mut canvas = Canvas::new(6, 4);
		draw(&mut canvas, &quad(), 4.0, [1.0; 2], &Fill::Image(&source, [1.0; 3]));
		assert!(canvas.pixels[0][0] > 0.99 && canvas.pixels[0][2] < 0.01);
		assert!(canvas.pixels[23][2] > 0.99 && canvas.pixels[23][0] < 0.01);
		// a solid fill at twice the scale
		let mut canvas = Canvas::new(12, 8);
		draw(&mut canvas, &quad(), 4.0, [2.0; 2], &Fill::Solid([0.0, 1.0, 0.0]));
		assert!(canvas.pixels.iter().all(|pixel| pixel[1] == 1.0 && pixel[3] == 1.0));
	}

	/// An R6 character's texture is 768 x 512 pixels with every limb on it, and an R15 torso's 388 x 272 ([`super::R6_WIDE`]).
	#[test]
	fn an_r6_texture_is_three_quarters_as_wide_as_its_sheets() {
		let studio = super::super::documented_tests::Studio::without_an_install("composite-size");
		let colors: Vec<[f32; 3]> = [1.0, 0.8, 0.6, 0.4, 0.2].map(|level| [level; 3]).to_vec();
		let canvas = super::canvas(&studio.renderer.assets, &Composite { layout: Layout::R6, colors: colors.clone(), pants: None, shirt: None, graphic: None, overlay: None }).unwrap();
		assert_eq!((canvas.width, canvas.height), (768, 512));
		for color in colors {
			assert!(canvas.pixels.iter().any(|pixel| pixel[..3] == color), "a limb is off the texture: {color:?}");
		}
		assert_eq!((super::sheets(Layout::R15Torso).size, super::sheets(Layout::R15Torso).wide), ((388.0, 272.0), 1.0));
	}
