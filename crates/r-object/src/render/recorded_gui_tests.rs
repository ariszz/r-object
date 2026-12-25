// parity-page: doc-tests area=world-gui
//! Canvas clipping and ViewportFrame lighting against Studio 0.751.0.7511587, recorded with our own automation tool
//! (studio-automation) at 2880 x 1620, display scale 3, graphics quality 21. All six frames agree at the points fixed
//! before recording. The client copied the ScreenGui into PlayerGui without spawning a character. The fixture
//! (fixtures/recorded/world-gui-clips.rbxl) has the same panels, cubes and cameras.
//! The stand-in fills Frames through their full extent. r-object clips them at the canvas. With clipping off,
//! r-interface handles the separate rule for children wholly outside the canvas.

use super::recorded_scenes::Shot;

static SCENE: Shot = Shot::installed("world-gui-clips", [1000.0, 50.0, 0.0], [1000.0, 50.0, -40.0], 70.0).with_gui_scale(3.0);

/// SurfaceGui.ClipsDescendants: "When set to true (default), portions of GuiObjects that fall outside of the SurfaceGui canvas borders
/// will not be drawn." A Frame 40 px past a 100 px canvas's edge stops at that edge with it on and runs on with it off.
/// Recording: automation/world-gui-clips/20261221T065417Z (take 1 of 3). Needs Roblox's default sky from an install.
#[test]
fn a_surface_gui_is_cut_at_its_canvas_as_recorded() {
	super::plain_frames::draw();
	SCENE.shows(&[
		([1041, 645], [223.0, 165.0, 20.0]), // SurfaceClips inside
		([1158, 751], [213.0, 12.0, 12.0]), // SurfaceClips over_in_canvas
		([1252, 751], [2.0, 2.0, 2.0]), // SurfaceClips over_past_edge
		([1287, 634], [2.0, 2.0, 2.0]), // SurfaceClips out
		([1744, 645], [223.0, 165.0, 20.0]), // SurfaceFree inside
		([1860, 751], [213.0, 12.0, 12.0]), // SurfaceFree over_in_canvas
		([1955, 751], [213.0, 12.0, 12.0]), // SurfaceFree over_past_edge
	]);
}

/// BillboardGui.ClipsDescendants: "When set to true (default), portions of GuiObjects that fall outside of the BillboardGui canvas
/// borders will not be drawn." A Frame 40 px past the billboard's edge stops there with it on and runs on with it off.
/// Recording: automation/world-gui-clips/20261221T065417Z (take 1 of 3). Needs Roblox's default sky from an install.
#[test]
fn a_billboard_is_cut_at_its_canvas_as_recorded() {
	super::plain_frames::draw();
	SCENE.shows(&[
		([1032, 286], [255.0, 160.0, 40.0]), // BillboardClips inside
		([1182, 421], [230.0, 30.0, 30.0]), // BillboardClips over_in_canvas
		([1300, 421], [3.0, 3.0, 3.0]), // BillboardClips over_past_edge
		([1347, 286], [3.0, 3.0, 3.0]), // BillboardClips out
		([1726, 286], [255.0, 160.0, 40.0]), // BillboardFree inside
		([1876, 421], [230.0, 30.0, 30.0]), // BillboardFree over_in_canvas
		([1996, 421], [230.0, 30.0, 30.0]), // BillboardFree over_past_edge
	]);
}

/// ViewportFrame.Ambient: "The lighting hue applied to the area within the ViewportFrame." Here (40, 120, 200) on a grey cube's three
/// sides, beside the same cube in a frame of the defaults.
/// Recording: automation/world-gui-clips/20261221T065417Z (take 1 of 3). Needs Roblox's default sky from an install.
#[test]
fn a_viewport_frames_ambient_lights_its_world_as_recorded() {
	super::plain_frames::draw();
	SCENE.shows(&[
		([360, 1130], [146.0, 146.0, 148.0]), // Defaults top
		([304, 1240], [146.0, 146.0, 148.0]), // Defaults left_face
		([416, 1240], [146.0, 146.0, 148.0]), // Defaults right_face
		([120, 960], [0.0, 0.0, 0.0]), // Defaults background
		([1050, 1130], [74.0, 103.3125, 148.0]), // Ambient top
		([994, 1240], [74.0, 103.875, 148.0]), // Ambient left_face
		([1106, 1240], [74.0, 103.25, 148.0]), // Ambient right_face
		([810, 960], [0.0, 0.0, 0.0]), // Ambient background
	]);
}

/// ViewportFrame.LightColor: "The color of the emitted light." Here (255, 140, 0) on the cube's three sides.
/// Recording: automation/world-gui-clips/20261221T065417Z (take 1 of 3). Needs Roblox's default sky from an install.
#[test]
fn a_viewport_frames_light_color_lights_its_world_as_recorded() {
	super::plain_frames::draw();
	SCENE.shows(&[
		([1740, 1130], [180.0, 146.0, 130.1875]), // LightColor top
		([1684, 1240], [180.0, 146.0, 130.75]), // LightColor left_face
		([1796, 1240], [180.0, 146.0, 130.125]), // LightColor right_face
		([1500, 960], [0.0, 0.0, 0.0]), // LightColor background
	]);
}

/// ViewportFrame.LightDirection: "representing the direction of the light source", here (1, -1, 0) where the default is (-1, -1, -1).
/// Recording: automation/world-gui-clips/20261221T065417Z (take 1 of 3). Needs Roblox's default sky from an install.
#[test]
fn a_viewport_frames_light_direction_turns_its_light_as_recorded() {
	super::plain_frames::draw();
	SCENE.shows(&[
		([2430, 1130], [150.0, 150.0, 152.0]), // LightDirection top
		([2374, 1240], [130.0, 128.0, 130.75]), // LightDirection left_face
		([2486, 1240], [130.0, 128.0, 130.125]), // LightDirection right_face
		([2190, 960], [0.0, 0.0, 0.0]), // LightDirection background
	]);
}
