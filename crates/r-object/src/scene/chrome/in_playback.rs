//! What the crate `playback` has of `scene::chrome`, which itself is in `scene`

use super::*;
use rbx_dom_weak::types::Ref;
use super::super::playback::Resolved;

/// Roblox's own GUI at the moment `resolved` stands at, from `document` at that moment (after `apply_state`): `None`
/// unless the document is a recording of play (a client's view; never a still of a place or model, which is Studio's
/// edit viewport and shows none).
pub fn read(document: &Document, resolved: &Resolved, device: Device) -> Option<Chrome> {
	if !document.play {
		return None;
	}
	let dom = &document.dom;
	// the frame the world shows at the moment ([`Resolved::frame_time`]): its GUI is that frame's too
	let time = resolved.frame_time();
	let player = root_child(document, "Players").and_then(|players| dom.get_by_ref(players)?.children().iter().copied().find(|&child| dom.get_by_ref(child).is_some_and(|instance| instance.class == "Player")));
	let player_instance = player.and_then(|player| dom.get_by_ref(player));
	let name = player_instance.map_or_else(|| "Player".to_string(), |player| props::string(player, "DisplayName").filter(|name| !name.is_empty()).unwrap_or_else(|| player.name.to_string()));
	let (stat_places, stats): (Vec<Ref>, Vec<Stat>) = player_instance
		.and_then(|player| player.children().iter().filter_map(|&child| dom.get_by_ref(child)).find(|child| child.name == "leaderstats"))
		.map(|folder| folder.children().iter().filter_map(|&child| Some((child, stat(dom.get_by_ref(child)?)?))).unzip())
		.unwrap_or_default();
	let has_humanoid = player_instance
		.and_then(|player| props::reference(player, "Character"))
		.filter(|&character| super::super::beams::drawn(document, character))
		.and_then(|character| humanoid_in(document, character))
		.is_some();
	let track = resolved.chrome_track((player, stat_places.clone()), || {
		let stats = stat_places
			.iter()
			.zip(&stats)
			.map(|(&place, stat)| {
				let read = |value: &serde_json::Value| match &stat.value {
					StatValue::Number(_) => value.as_f64().map(StatValue::Number),
					StatValue::Text(_) => value.as_str().map(|text| StatValue::Text(text.to_string())),
					StatValue::Flag(_) => value.as_bool().map(StatValue::Flag),
				};
				resolved.steps(place, "Value").iter().filter_map(|(at, value)| Some((*at, read(value)?))).collect()
			})
			.collect();
		let switches = Switch::ALL.map(|switch| switch_steps(document, resolved, switch));
		let health = player.map_or(Steps { file: None, changes: Vec::new() }, |player| local_health(document, resolved, player));
		let flashes = flashes(&switches[Switch::Health.place()], &health);
		let bar_from = bar_from(&switches[Switch::Health.place()], &health);
		Track { frames: resolved.frames_to_come().to_vec(), switches, health, stats, flashes, bar_from }
	});
	Some(Chrome { device, name, stats, ..at(time, has_humanoid, &track) })
}

/// A core GUI switch over the recording (an older recording has no ~StarterGui: all on).
fn switch_steps(document: &Document, resolved: &Resolved, switch: Switch) -> Steps<bool> {
	let starter = root_child(document, "StarterGui");
	let instance = starter.and_then(|starter| document.dom.get_by_ref(starter));
	let file = match starter.and_then(|starter| resolved.file_value(starter, switch.property())) {
		Some(value) => value.as_bool().unwrap_or(true),
		None => instance.is_none_or(|instance| props::bool(instance, switch.property(), true)),
	};
	let changes = starter.map(|starter| resolved.steps(starter, switch.property())).unwrap_or_default();
	Steps { file, changes: changes.iter().map(|(at, value)| (*at, value.as_bool().unwrap_or(true))).collect() }
}

/// A Humanoid's [`HumanoidSteps`], given what it is in (its Health_XML is the live Health only in a recording that keeps
/// ~StarterGui; an older one wrote the engine's default, and is drawn at full health).
fn humanoid_steps(document: &Document, resolved: &Resolved, humanoid: Ref, parent: Steps<Ref>) -> HumanoidSteps {
	let instance = document.dom.get_by_ref(humanoid);
	let file_max = instance.map_or(100.0, |instance| resolved.file_value(humanoid, "MaxHealth").as_ref().and_then(serde_json::Value::as_f64).unwrap_or_else(|| props::f32(instance, "MaxHealth", 100.0) as f64));
	let file_health = instance.filter(|_| keeps_live_health(document)).map_or(file_max, |instance| props::f32(instance, "Health_XML", file_max as f32) as f64);
	// (a value r-object cannot read is the file's)
	let steps = |property: &str, file: f64| Steps { file, changes: resolved.steps(humanoid, property).iter().map(|(at, value)| (*at, value.as_f64().unwrap_or(file))).collect() };
	HumanoidSteps { parent, health: steps("Health", file_health), max: steps("MaxHealth", file_max) }
}

/// Health and MaxHealth over the recording of the Humanoid of `player`'s character: of each character it has in it, while it
/// is the player's and the Humanoid is in it.
fn local_health(document: &Document, resolved: &Resolved, player: Ref) -> Steps<Option<(f64, f64)>> {
	let dom = &document.dom;
	let characters = match resolved.reference_steps(player, "Character") {
		Some((file, changes)) => Steps { file, changes: changes.to_vec() },
		None => Steps { file: dom.get_by_ref(player).and_then(|player| props::reference(player, "Character")).unwrap_or(Ref::none()), changes: Vec::new() },
	};
	let of: std::collections::HashSet<Ref> = characters.changes.iter().map(|(_, character)| *character).chain([characters.file]).filter(|character| character.is_some()).collect();
	let is_humanoid = |referent: Ref| dom.get_by_ref(referent).is_some_and(|instance| instance.class == "Humanoid");
	// the Humanoids that are in one of them at some time, with where each is over time
	let moved = resolved.parent_steps().filter(|(referent, file, changes)| is_humanoid(*referent) && (of.contains(file) || changes.iter().any(|(_, parent)| of.contains(parent))));
	let mut humanoids: Vec<HumanoidSteps> = moved.map(|(humanoid, file, changes)| humanoid_steps(document, resolved, humanoid, Steps { file, changes: changes.to_vec() })).collect();
	for &character in &of {
		for &child in dom.get_by_ref(character).map(|character| character.children()).unwrap_or_default() {
			if is_humanoid(child) && resolved.parent_steps().all(|(referent, ..)| referent != child) {
				humanoids.push(humanoid_steps(document, resolved, child, Steps { file: character, changes: Vec::new() }));
			}
		}
	}
	let at = |time: f32| {
		let character = Some(characters.at(time)).filter(|character| character.is_some())?;
		let humanoid = humanoids.iter().find(|humanoid| humanoid.parent.at(time) == character)?;
		Some((humanoid.health.at(time), humanoid.max.at(time)))
	};
	let mut times: Vec<f32> = characters.changes.iter().map(|(time, _)| *time).collect();
	for HumanoidSteps { parent, health, max } in &humanoids {
		times.extend(parent.changes.iter().map(|(time, _)| *time).chain(health.changes.iter().chain(&max.changes).map(|(time, _)| *time)));
	}
	times.sort_by(f32::total_cmp);
	times.dedup();
	let file = at(f32::NEG_INFINITY);
	let mut changes: Vec<(f32, Option<(f64, f64)>)> = Vec::new();
	for time in times {
		let now = at(time);
		if now != changes.last().map_or(file, |(_, before)| *before) {
			changes.push((time, now));
		}
	}
	Steps { file, changes }
}
