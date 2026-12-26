//! What the crate `compare` has of `studio::calibrate::timeline`, which itself is in `calibrate-scenes`

use super::*;
use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use crate::studio::compare::CaptureSession;
use std::time::Duration;
use std::time::Instant;

/// Plays `timeline` in the capture Studio and keeps the frame nearest its moment (or reads the
/// capture cache): the frame's pixels (the marker blanked) and its times.
#[cfg(windows)]
pub(crate) fn capture(session: &mut CaptureSession, camera: &Camera, timeline: &Timeline, document: &Document, model_key: u64, exposure: f32, rerender: Option<&std::path::Path>) -> Result<crate::studio::evidence::Picture> {
	let (width, height) = (session.width, session.height);
	let marker = Marker::new(camera, width, height);
	let script = runner(timeline, document, model_key, &marker, exposure)?;
	session.key_setup(&script);
	let cold = std::env::var_os("R_OBJECT_TIMELINE_COLD").is_some();
	session.key_record(&serde_json::to_vec(&(timeline.playback.time, cold))?);
	if let Some(dir) = rerender {
		return session.rerender(dir, camera, true);
	}
	if let Some(cached) = session.lookup(camera, true)? {
		return Ok(cached);
	}
	session.set_camera(camera)?;
	session.check_camera(camera, "before capturing")?;
	let studio = session.studio()?;
	let window = studio.window()?;
	let scale = window.dpi as f32 / 96.0;
	let (logical_width, logical_height) = studio.viewport()?;
	let viewport = crate::studio::capture::find_viewport(window.hwnd, (logical_width * scale).round() as i32, (logical_height * scale).round() as i32).context("the capture Studio's viewport window")?;
	// a texture's first frames in Studio show a low-resolution copy (particle-streaming: a fresh
	// texture's particles 2.7 times less sharp on its first run, 1.65 times after
	// ContentProvider:PreloadAsync, as sharp after a warm-up; particle-outer: an effect's thin crescents
	// all but gone): the timeline plays once uncaptured, then again for the capture
	// (`R_OBJECT_TIMELINE_COLD=1` skips the warm-up)
	if !cold {
		let result = studio.luau(&script).context("starting the timeline (warm-up)")?;
		if !result.contains("started") {
			bail!("the timeline did not start: {result}");
		}
		let warm = Instant::now();
		while warm.elapsed() < Duration::from_secs_f32(timeline.duration + 3.0) {
			std::thread::sleep(Duration::from_millis(200));
			if studio.luau("return if _G.__r_object_timeline and _G.__r_object_timeline.done then 'done' else 'running'")?.contains("done") {
				break;
			}
		}
		std::thread::sleep(Duration::from_millis(WARM_SETTLE_MS));
	}
	let result = studio.luau(&script).context("starting the timeline")?;
	if !result.contains("started") {
		bail!("the timeline did not start: {result}");
	}
	// frames as fast as they come, kept near the moment wanted: its frame index at the frame rate
	// seen so far (a nominal 59 a second until then; the capture Studio's RenderStepped has run at
	// up to 240 for a while)
	let start = Instant::now();
	let mut kept: Vec<(u32, Vec<u8>)> = Vec::new();
	let mut seen = 0;
	let mut first: Option<(u32, Instant)> = None;
	let mut rate = 59.0f32;
	while start.elapsed() < Duration::from_secs_f32(timeline.duration + 1.5) {
		let (w, h, rgba) = crate::studio::capture::capture(viewport.hwnd)?;
		if (w, h) != (width, height) {
			bail!("captured {w}x{h}, expected {width}x{height}");
		}
		let Some(index) = marker.decode(&rgba, width) else {
			if seen > 0 && start.elapsed() > Duration::from_secs_f32(timeline.duration * 0.5 + 0.5) {
				break;
			}
			continue;
		};
		seen += 1;
		match first {
			None => first = Some((index, Instant::now())),
			Some((first_index, at)) if index > first_index + 10 => rate = (index - first_index) as f32 / at.elapsed().as_secs_f32().max(1e-3),
			_ => {}
		}
		let wanted = (timeline.playback.time * rate).round() as i64;
		let reach = (24.0 * (rate / 59.0).max(1.0)).round() as i64;
		if (index as i64 - wanted).abs() <= reach && !kept.iter().any(|(kept, _)| *kept == index) {
			kept.push((index, rgba));
			// at most 48 frames in memory: the nearest to the moment
			if kept.len() > 48
				&& let Some(farthest) = (0..kept.len()).max_by_key(|&slot| (kept[slot].0 as i64 - wanted).abs())
			{
				kept.swap_remove(farthest);
			}
		}
	}
	let times_text = studio.luau("local timeline = _G.__r_object_timeline local parts = {} for index, time in timeline.times do parts[index] = string.format('%.6f', time) end return (timeline.done and 'done ' or 'running ') .. table.concat(parts, ',')")?;
	let times: Vec<f32> = times_text.trim().split_once(' ').map(|(_, list)| list).unwrap_or_default().split(',').filter_map(|value| value.trim().parse().ok()).collect();
	let best = kept
		.into_iter()
		.filter(|(index, _)| (*index as usize) < times.len())
		.min_by(|a, b| (times[a.0 as usize] - timeline.playback.time).abs().total_cmp(&(times[b.0 as usize] - timeline.playback.time).abs()));
	let Some((index, mut rgba)) = best else {
		bail!("no frame of the timeline near {} s was captured ({seen} marked frames, {} frame times)", timeline.playback.time, times.len());
	};
	let captured = Captured { time: times[index as usize], frames: times[..=index as usize].to_vec() };
	blank(&mut rgba, width, marker.rect);
	session.check_camera(camera, "after capturing")?;
	session.store(camera, rgba, seen, Some(serde_json::to_vec(&captured)?))
}

/// The scene r-object draws for a timeline run: the experiment's model at the captured frame's time,
/// with Studio's frame times.
pub fn scene(bytes: &[u8], timeline: &Timeline, captured: &Captured) -> Result<crate::scene::Scene> {
	let mut document = crate::scene::load::read_bytes(bytes)?;
	let mut playback = timeline.playback.clone();
	playback.time = captured.time;
	playback.frames = Some(captured.frames.clone());
	let resolved = playback.resolve(&document)?;
	resolved.apply_state(&mut document)?;
	let mut scene = crate::scene::extract::extract(&document);
	resolved.apply_history(&document, &mut scene);
	Ok(scene)
}
