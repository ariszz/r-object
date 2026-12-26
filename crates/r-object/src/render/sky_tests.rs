	use super::*;
	use crate::render::fixture_state::FixtureState;

	/// Clips' frames ask for their sky's maps on rayon's threads (each clip's producer; a service draws
	/// several clips at once). When the skybox cannot load, each falls back to the gradient sky, made
	/// once: the thread making it must not take on another frame that waits for it (made on the
	/// frame's worker, the first round hung).
	#[test]
	fn frames_whose_skybox_fails_share_the_gradient_sky() {
		let state = FixtureState::new("sky");
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Arc::new(Renderer::new(gpu, assets).expect("a renderer"));
		let mut scene = Scene::default();
		scene.environment.sky = Some(crate::scene::environment::Sky { skybox: std::array::from_fn(|face| format!("rbxasset://textures/sky/missing-{face}.tex")), ..Default::default() });
		let (sender, receiver) = std::sync::mpsc::channel();
		let rounds = 200;
		std::thread::spawn(move || {
			for _ in 0..rounds {
				// the gradient sky made again each round, asked for by several clips' producers at once
				renderer.environments.shrink_to(0);
				let fallbacks: usize = std::thread::scope(|scope| {
					let clips: Vec<_> = (0..8)
						.map(|_| scope.spawn(|| (0..4).into_par_iter().filter(|_| renderer.prepare_environment(&scene).missing.iter().any(|reason| reason.contains("gradient sky"))).count()))
						.collect();
					clips.into_iter().map(|clip| clip.join().unwrap_or(0)).sum()
				});
				let _ = sender.send(fallbacks);
			}
		});
		for round in 0..rounds {
			let fallbacks = receiver.recv_timeout(std::time::Duration::from_secs(60)).unwrap_or_else(|_| panic!("round {round}: the frames waited on each other for the gradient sky"));
			assert_eq!(fallbacks, 32);
		}
	}
