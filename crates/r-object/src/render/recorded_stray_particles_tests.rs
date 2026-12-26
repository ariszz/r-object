// parity-page: measured-rules group="Particles of an emitter that stops"
//! Which frames' particles are left of a ParticleEmitter that is switched off, cleared or taken out of the world, against an unmodified
//! Studio, recorded through its documented scripting API and screen captures (studio-public-api stray-particles: edge.luau, edge2.luau
//! and edge3.luau, takes of a play test's client from two separate sessions, Studio 0.751.0.7511605). The recordings' emitters stand on
//! parts that move on a place each frame and send out particles that stay where they came out, so that each frame's lie in a place of
//! their own. A client's emitter that is off and holds no particle takes no step: so the frame it is switched off in counts its Rate
//! only while a particle of it lives on, or an Emit waits.

use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::NumberRange;

use super::particles::in_scene::expired;
use super::vfx_docs_tests::play;
use crate::scene::build::{ModelBuilder, PartSpec};
use crate::scene::playback::{Action, Emit, Playback};

const NOTHING: [u32; 0] = [];

/// The time of a frame as a recording writes it.
fn at(frame: u32) -> f32 {
	((f64::from(frame) / 60.0 * 1e5).round() / 1e5) as f32
}

fn act(frame: u32) -> Action {
	Action { at: at(frame), target: "Docs.Holder.Jet".into(), ..Default::default() }
}

fn switch(frame: u32, on: bool) -> Action {
	Action { enabled: Some(on), ..act(frame) }
}

fn clear(frame: u32) -> Action {
	Action { clear: true, ..act(frame) }
}

fn emit(frame: u32) -> Action {
	Action { emit: Some(Emit::Count(1)), ..act(frame) }
}

/// The emitter, its part or what holds that leaves the world for good: a recording switches it off in that frame and clears it 0.00001 s later.
fn leave(frame: u32) -> [Action; 2] {
	[switch(frame, false), Action { at: (((f64::from(frame) / 60.0 * 1e5).round() + 1.0) / 1e5) as f32, ..clear(frame) }]
}

/// The frames the particles come from that are drawn in frame `last`, of an emitter that starts `on`. `listed`: the playback lists its frames.
fn frames_left(on: bool, lifetime: f32, actions: Vec<Action>, last: u32, listed: bool) -> Vec<u32> {
	let mut model = ModelBuilder::new("Docs");
	let holder = model.part(&PartSpec { name: "Holder".into(), ..Default::default() });
	let jet = InstanceBuilder::new("ParticleEmitter").with_name("Jet").with_property("Enabled", on).with_property("Rate", 400.0f32);
	model.child(holder, jet.with_property("Lifetime", NumberRange::new(lifetime, lifetime)));
	// a recording at 60 frames a second lists no frames: they are every 1/60 s from 0, up to half of its last decimal off the times it writes
	let time = if listed { at(last) } else { last as f32 / 60.0 };
	let mut scene = play(&mut model.into_document(), Playback { time, frames: listed.then(|| (0..=last).map(at).collect()), actions, ..Default::default() });
	let emitter = scene.particles.remove(0);
	let births = emitter.births.as_ref().expect("a playback's births");
	births.iter().filter(|birth| !expired(emitter.age(birth), emitter.lived(birth), lifetime)).map(|birth| (birth.at * 60.0).round() as u32).collect()
}

/// The same, each frame once, whether or not the playback lists them.
fn seen(on: bool, lifetime: f32, actions: Vec<Action>, last: u32) -> Vec<u32> {
	let [frames, listed] = [false, true].map(|listed| {
		let mut frames = frames_left(on, lifetime, actions.clone(), last, listed);
		frames.sort_unstable();
		frames.dedup();
		frames
	});
	assert_eq!(frames, listed, "with and without a list of frames");
	frames
}

/// "Clear" in frame 10 keeps that frame's particles as long as the emitter stays on, and leaves nothing of one that is off.
#[test]
fn a_clear_leaves_the_frames_particles_only_while_the_emitter_is_on() {
	let after = |actions: Vec<Action>| seen(true, 5.0, actions, 14);
	let from = |first: u32, last: u32| (first..=last).collect::<Vec<_>>();
	assert_eq!(after(vec![]).last(), Some(&14));
	assert_eq!(after(vec![clear(10)]), from(10, 14));
	assert_eq!(after(vec![switch(10, false)]).last(), Some(&10), "switched off alone, the frame still counts");
	assert_eq!(after(vec![switch(10, false), clear(10)]), NOTHING);
	assert_eq!(after(vec![clear(10), switch(10, false)]), NOTHING);
	assert_eq!(after(vec![switch(10, false), clear(10), switch(10, true)]), from(10, 14));
	assert_eq!(after(vec![clear(10), switch(11, false)]), from(10, 11));
	assert_eq!(after(vec![switch(10, false), clear(11)]), NOTHING);
	assert_eq!(after(vec![switch(10, false), switch(11, true), clear(12)]), from(12, 14));
	assert_eq!(after(vec![switch(10, false), clear(10), switch(11, true)]), from(12, 14));
	assert_eq!(after(vec![emit(10), switch(10, false), clear(10)]), NOTHING);
	// an Emit that waits has the emitter take its step, which counts the Rate too
	assert_eq!(after(vec![switch(10, false), clear(10), emit(10)]), [10]);
	assert!(frames_left(true, 5.0, vec![switch(10, false), clear(10), emit(10)], 14, false).len() > 1);
	// a clear a script makes between two frames waits for the next, as everything else does
	let between = |time: f32| Action { at: at(10) + time, ..clear(10) };
	assert_eq!(after(vec![between(3e-5)]), from(11, 14));
	assert_eq!(after(vec![between(0.01)]), from(11, 14));
	assert_eq!(after(vec![clear(0)]), after(vec![]));
}

#[test]
fn an_emitter_that_leaves_the_world_leaves_no_particles() {
	// (the last ones past 256 s, where an f32's step is three times the 0.00001 s)
	for frame in (5..=90).chain([482, 1000, 5000]).chain(15361..=15366) {
		assert_eq!(seen(true, 5.0, leave(frame).into(), frame), NOTHING, "gone in frame {frame}, drawn there");
		assert_eq!(seen(true, 5.0, leave(frame).into(), frame + 4), NOTHING, "gone in frame {frame}, drawn four later");
	}
	assert_eq!(seen(true, 5.0, [vec![switch(10, false)], leave(11).into()].concat(), 14), NOTHING);
}

/// Switched off in frame 10, with and without a particle that lives on through its step.
#[test]
fn an_empty_emitter_counts_no_rate_in_the_frame_it_is_switched_off() {
	let off = |lifetime: f32, before: Vec<Action>, last: u32| seen(false, lifetime, [before, vec![switch(10, false)]].concat(), last);
	assert_eq!(off(5.0, vec![switch(9, true)], 14), NOTHING);
	assert_eq!(off(5.0, vec![switch(8, true)], 14), [9, 10]);
	assert_eq!(off(5.0, vec![emit(8), switch(9, true)], 14), [8, 10]);
	assert_eq!(off(5.0, vec![switch(9, true), emit(9)], 14), [9, 10]);
	assert_eq!(off(5.0, vec![switch(9, true), emit(10)], 14), [10]);
	assert_eq!(off(5.0, vec![switch(9, true), emit(10), clear(10)], 14), NOTHING);
	assert_eq!(off(5.0, vec![switch(8, true), clear(9)], 14), [9, 10]);
	assert_eq!(off(0.001, vec![switch(1, true)], 10), NOTHING, "all of them die in that step");
	assert_eq!(seen(true, 0.001, vec![], 10), [10], "left on, they are followed by others");
	assert_eq!(off(0.02, vec![emit(8), switch(9, true)], 10), NOTHING);
	assert_eq!(off(0.02, vec![emit(9), switch(9, true)], 10), [9, 10]);
	assert_eq!(off(1.0 / 60.0, vec![emit(9), switch(9, true)], 10), NOTHING, "a Lifetime of one frame ends in the next");
	// held in that frame (TimeScale 0): what died in it is gone, as the clock of its Lifetime still runs then
	let held = Action { time_scale: Some(0.0), ..switch(10, false) };
	assert_eq!(seen(false, 0.001, vec![emit(9), switch(9, true), held], 10), NOTHING);
}
