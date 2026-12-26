//! What the crate `compare` has of `studio::calibrate::particles`, which itself is in `calibrate-scenes`

use super::*;
use glam::Affine3A;
use glam::Vec3;


/// A real model's particles at their steady state (`particle-model:<file>` or
/// `particle-model:<file>|<instance path>` for a part of a place, e.g. an NPC with an aura): the
/// default lighting and sky (a place's own sky need not load in the capture Studio), the default
/// orbit view and a closer one; Studio's mean over a burst of frames against r-object's mean over seeded
/// snapshots. Named after the model: `particle-model-<last two names of the path>`.
pub fn particle_model(spec: &str) -> anyhow::Result<Experiment> {
	let (path, select) = match spec.split_once('|') {
		Some((path, select)) => (path, Some(select)),
		None => (spec, None),
	};
	let names: Vec<String> = match select {
		Some(select) => select.replace("[\"", ".").replace("\"]", ".").split('.').filter(|name| !name.is_empty()).map(str::to_string).collect(),
		None => vec![std::path::Path::new(path).file_stem().unwrap_or_default().to_string_lossy().into_owned()],
	};
	let label: String = names[names.len().saturating_sub(2)..].join("-").to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
	let name = format!("particle-model-{label}");
	let name = name.as_str();
	let mut document = crate::scene::load::read_file(std::path::Path::new(path))?;
	if let Some(select) = select {
		document.select(select)?;
	}
	let scene = crate::scene::extract::extract(&document);
	let longest = scene.particles.iter().map(|emitter| emitter.lifetime.0.max(emitter.lifetime.1) / emitter.time_scale.max(0.05)).fold(0.0f32, f32::max);
	let environment = Environment::default();
	let model = super::super::from_document("ParticleModel", document);
	let runs = vec![
		Run { label: "orbit".into(), environment: environment.clone(), camera: CameraSpec::Orbit { yaw: 30.0, pitch: 20.0, distance: None, padding: 0.08, target: None, fov: 50.0 } },
		Run { label: "close".into(), environment, camera: CameraSpec::Orbit { yaw: -20.0, pitch: 10.0, distance: None, padding: 0.3, target: None, fov: 30.0 } },
	];
	for run in &runs {
		register(name, &run.label, steady(longest.min(20.0) + 0.5, 16));
	}
	Ok(Experiment { name: name.into(), model, probes: Vec::new(), runs })
}

/// A scene's emitters in their steady state seen from its own camera (`particle-view:<file>|<instance
/// path>|<eye x,y,z>|<target x,y,z>|<fov>`, e.g. a cutscene record's scene.rbxm and a camera of its
/// track): every emitter under the path switched on at its own TimeScale, over black (a black wall
/// 3,000 studs past the target), in the dark; Studio's mean over a burst of frames against r-object's mean
/// over seeded snapshots; a sixth field keeps only the emitters of those names (comma-separated, empty:
/// all) and names the experiment after them, a seventh lays the file's Lighting children at those paths
/// (comma-separated: post effects, an Atmosphere, a Sky) over the dark. Named
/// `particle-view-<last two names of the path>[-<kept>][-lit]`.
pub fn particle_view(spec: &str) -> anyhow::Result<Experiment> {
	let fields: Vec<&str> = spec.split('|').collect();
	anyhow::ensure!((5..=7).contains(&fields.len()), "particle-view:<file>|<instance path>|<eye x,y,z>|<target x,y,z>|<fov>[|<emitter names>[|<Lighting child paths>]]");
	let kept: Option<Vec<&str>> = fields.get(5).filter(|names| !names.trim().is_empty()).map(|names| names.split(',').map(str::trim).collect());
	let mut environment = dark();
	if let Some(paths) = fields.get(6) {
		for path in paths.split(',').map(str::trim).filter(|path| !path.is_empty()) {
			// Lighting's own properties as Name=value (a colour as r/g/b, 0-1)
			if let Some((property, value)) = path.split_once('=') {
				let numbers: Vec<f32> = value.split('/').map(|part| part.trim().parse::<f32>()).collect::<Result<_, _>>()?;
				let color = |numbers: &[f32]| if numbers.len() == 3 { Vec3::new(numbers[0], numbers[1], numbers[2]) } else { Vec3::splat(numbers[0]) };
				match property.trim() {
					"ClockTime" => environment.clock_time = numbers[0],
					"Brightness" => environment.brightness = numbers[0],
					"GeographicLatitude" => environment.geographic_latitude = numbers[0],
					"EnvironmentDiffuseScale" => environment.environment_diffuse_scale = numbers[0],
					"EnvironmentSpecularScale" => environment.environment_specular_scale = numbers[0],
					"ExposureCompensation" => environment.exposure_compensation = numbers[0],
					"Ambient" => environment.ambient = color(&numbers),
					"OutdoorAmbient" => environment.outdoor_ambient = color(&numbers),
					"ColorShift_Top" => environment.color_shift_top = color(&numbers),
					"ColorShift_Bottom" => environment.color_shift_bottom = color(&numbers),
					other => anyhow::bail!("particle-view: no Lighting property {other:?}"),
				}
				continue;
			}
			let mut lighting = crate::scene::load::read_file(std::path::Path::new(fields[0]))?;
			lighting.select(path)?;
			let child = lighting.dom.get_by_ref(lighting.roots[0]).ok_or_else(|| anyhow::anyhow!("broken DOM"))?;
			environment.apply_child(child);
		}
	}
	let vector = |text: &str| -> anyhow::Result<Vec3> {
		let values: Vec<f32> = text.split(',').map(|value| value.trim().parse::<f32>()).collect::<Result<_, _>>()?;
		anyhow::ensure!(values.len() == 3, "{text:?} is not x,y,z");
		Ok(Vec3::new(values[0], values[1], values[2]))
	};
	let (eye, target, fov) = (vector(fields[2])?, vector(fields[3])?, fields[4].trim().parse::<f32>()?);
	let names: Vec<String> = fields[1].replace("[\"", ".").replace("\"]", ".").split('.').filter(|name| !name.is_empty()).map(str::to_string).collect();
	let mut label: String = names[names.len().saturating_sub(2)..].join("-");
	if let Some(kept) = &kept {
		label = format!("{label}-{}", kept.join("-"));
	}
	if fields.len() == 7 {
		label.push_str("-lit");
	}
	let label: String = label.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
	let name = format!("particle-view-{label}");
	let mut document = crate::scene::load::read_file(std::path::Path::new(fields[0]))?;
	document.select(fields[1])?;
	for referent in document.dom.descendants_of(document.dom.root_ref()).map(|instance| instance.referent()).collect::<Vec<_>>() {
		let Some(instance) = document.dom.get_by_ref_mut(referent) else { continue };
		if instance.class == "ParticleEmitter" {
			if kept.as_ref().is_some_and(|kept| !kept.contains(&instance.name.as_str())) {
				document.dom.destroy(referent);
				continue;
			}
			instance.properties.insert("Enabled".into(), true.into());
		}
	}
	let scene = crate::scene::extract::extract(&document);
	let longest = scene.particles.iter().map(|emitter| emitter.lifetime.0.max(emitter.lifetime.1) / emitter.time_scale.max(0.05)).fold(0.0f32, f32::max);
	let mut model = super::super::from_document("ParticleView", document);
	let ahead = (target - eye).normalize();
	model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_rotation_translation(glam::Quat::from_rotation_arc(Vec3::Z, ahead), target + ahead * 3000.0), size: Vec3::new(2048.0, 2048.0, 1.0), color: [0, 0, 0], cast_shadow: false, ..Default::default() });
	let runs = vec![Run { label: "view".into(), environment, camera: CameraSpec::LookAt { eye: eye.into(), target: target.into(), fov } }];
	let luau = format!(
		"local emitters = {{}}
for _, e in workspace.RObjectCapture:GetDescendants() do
	if e:IsA(\"ParticleEmitter\") then
		e.Enabled = true
		e:Clear()
		table.insert(emitters, e)
	end
end
task.wait({})
return #emitters",
		longest.min(30.0) + 0.5
	);
	register(&name, "view", Setup { luau, bursts: Vec::new(), counts: Vec::new(), seeds: 64 });
	Ok(Experiment { name, model, probes: Vec::new(), runs })
}
