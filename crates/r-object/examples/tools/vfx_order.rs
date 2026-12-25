// The draw order of a sweep batch's emitters at a moment (CPU only: the batch's model, playback,
// camera and Studio's frame times, simulated, nothing drawn): each emitter's depth (its position's,
// moved by ZOffset), largest Size, how far the eye is from its box (ParticleEmitter::reach), and where it
// falls in r-object's order:
//   cargo run -p r-object --release --example tools -- vfx_order <batch dir> <moment label, e.g. t0.1> [path filter]
pub fn main() -> anyhow::Result<()> {
	use anyhow::Context;
	use r_object::render::camera::CameraSpec;
	use r_object::scene::particles::from_box;
	use r_object::studio::calibrate::timeline::{Captured, Timeline, scene};

	let mut args = std::env::args().skip(1);
	let batch = std::path::PathBuf::from(args.next().context("batch dir")?);
	let label = args.next().context("moment label")?;
	let filter = args.next().unwrap_or_default();
	let bytes = std::fs::read(batch.join("model.rbxm"))?;
	let playback = r_object::studio::calibrate::timeline::stored_playback(&batch.join("playback.json"))?;
	let record: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(batch.join("camera.json"))?)?;
	let spec: CameraSpec = serde_json::from_value(record["camera"].clone())?;
	let camera = spec.place(None, 1644, 1116);
	let captured: Captured = serde_json::from_str(&std::fs::read_to_string(batch.join(&label).join("studio.json"))?)?;
	let scene = scene(&bytes, &Timeline { playback, duration: 0.0 }, &captured)?;
	struct Row {
		path: String,
		depth: f32,
		largest: f32,
		reach: f32,
		count: usize,
		emission: f32,
		brightness: f32,
	}
	let mut rows = Vec::new();
	for emitter in &scene.particles {
		if !emitter.path.contains(&filter) {
			continue;
		}
		let particles: Vec<_> = r_object::render::particles::simulate(emitter).into_iter().filter(|particle| particle.opacity > 0.01 && particle.size > 0.0).collect();
		if particles.is_empty() {
			continue;
		}
		let position = glam::Vec3::from(emitter.cframe.translation);
		rows.push(Row {
			path: emitter.path.clone(),
			depth: camera.depth(position) - emitter.z_offset,
			largest: emitter.largest_size(),
			reach: from_box(emitter.reach(particles.iter().map(|particle| particle.position)), camera.eye - position),
			count: particles.len(),
			emission: emitter.light_emission,
			brightness: emitter.brightness,
		});
	}
	// back to front: deeper first; at one depth the one whose box is nearest to the eye first (r-object's rule)
	let mut r_object_order: Vec<usize> = (0..rows.len()).collect();
	r_object_order.sort_by(|&a, &b| rows[b].depth.total_cmp(&rows[a].depth).then(rows[a].reach.total_cmp(&rows[b].reach)));
	println!("{:>3}  {:60} {:>8} {:>7} {:>7} {:>5} {:>5} {:>5}", "r-object", "emitter", "depth", "largest", "reach", "count", "LE", "B");
	for (place, &index) in r_object_order.iter().enumerate() {
		let row = &rows[index];
		println!("{place:3}  {:60} {:8.3} {:7.3} {:7.3} {:5} {:5.1} {:5.1}", row.path.chars().rev().take(60).collect::<String>().chars().rev().collect::<String>(), row.depth, row.largest, row.reach, row.count, row.emission, row.brightness);
	}
	Ok(())
}
