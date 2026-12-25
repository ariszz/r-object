//! What a surface mirrors of the sky at dawn, dusk and night, against recordings of Studio 0.751.0.7511587 at graphics
//! quality level 21 made with our own automation tool (studio-automation), one test an hour: a white Metal ball and a black
//! SmoothPlastic ball under Roblox's default sky alone (Brightness 0, no Ambient or OutdoorAmbient, no sun, moon or stars,
//! ExposureCompensation 3). Neither ball has a lit colour of its own, so all it shows is the sky it mirrors and the faint
//! light on top (mesh.wgsl MIRROR_GLOW). The points were fixed from the scene's geometry before r-object drew it, each the
//! mean of the 4x4 pixels round it in the recording's first take: change r-object, not a level or a point.
//!
//! Every test reads the same eight points, in this order: the metal ball where it mirrors 12 and 3 degrees over the horizon,
//! then 8 and 18 degrees under it; the metal ball left, then right of its middle, seen at a cosine of 0.6; the black ball
//! left, then right of its middle, seen at a cosine of 0.35.
//!
//! These hold the rule and are not on the parity page: the rule was chosen on recordings of this set, so they are no
//! independent match. The scenes are lit by Roblox's default sky, which r-object reads from the user's own install
//! (recorded_scenes.rs).

use super::recorded_scenes::Shot;

static THE_LAST_LIGHT_BEFORE_DUSK: Shot = Shot::installed("lane-sky-balls-clock-17-75", [64.0, 22.0, -46.0], [64.0, 20.0, -64.0], 50.0);
static DUSK: Shot = Shot::installed("lane-sky-balls-clock-18", [64.0, 22.0, -46.0], [64.0, 20.0, -64.0], 50.0);
static THE_EVENING: Shot = Shot::installed("lane-sky-balls-clock-19", [64.0, 22.0, -46.0], [64.0, 20.0, -64.0], 50.0);
static MIDNIGHT: Shot = Shot::installed("lane-sky-balls-clock-0", [64.0, 22.0, -46.0], [64.0, 20.0, -64.0], 50.0);
static DAWN: Shot = Shot::installed("lane-sky-balls-clock-5-5", [64.0, 22.0, -46.0], [64.0, 20.0, -64.0], 50.0);
static SUNRISE: Shot = Shot::installed("lane-sky-balls-clock-6-25", [64.0, 22.0, -46.0], [64.0, 20.0, -64.0], 50.0);

/// The sky mirrored as the sky begins to dim, 17:45. Recording:
/// automation/3d-light/lane-sky-balls-clock-17-75-latitude-0/2026-12-20-142728-b32076 (studio-automation, take 1 read).
/// Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 1 of 8 differ: [1913, 862]: [47.8, 62.8, 56.8], Studio [45.75, 62.625, 56.75]"]
fn surfaces_mirror_the_sky_of_the_last_light_before_dusk() {
	THE_LAST_LIGHT_BEFORE_DUSK.shows(&[
		([1905, 787], [35.875, 54.0625, 50.0625]),
		([1914, 821], [46.0, 59.4375, 51.625]),
		([1913, 862], [45.75, 62.625, 56.75]),
		([1918, 899], [34.6875, 57.9375, 57.5]),
		([1612, 776], [37.5, 56.0, 49.0]),
		([2258, 792], [50.125, 62.0, 52.6875]),
		([561, 755], [5.8125, 9.8125, 8.9375]),
		([1313, 740], [6.6875, 10.5625, 9.8125]),
	]);
}

/// The sky mirrored at dusk, 18:00. Recording:
/// automation/3d-light/lane-sky-balls-clock-18-latitude-0/2026-12-20-142802-bae514 (studio-automation, take 1 read). Needs
/// Roblox's default sky from an install.
#[ignore = "known failing: 3 of 8 differ: [1918,899] [35.0, 26.3, 10.0], Studio [31.8, 25.4, 9.0]; [1612,776] [41.2, 25.8, 8.0], Studio [39.1, 25.0, 7.0]"]
#[test]
fn surfaces_mirror_the_sky_of_dusk() {
	DUSK.shows(&[
		([1905, 787], [42.9375, 25.75, 8.75]),
		([1914, 821], [48.125, 28.4375, 9.9375]),
		([1913, 862], [45.0625, 29.5, 9.75]),
		([1918, 899], [31.75, 25.375, 9.0]),
		([1612, 776], [39.0625, 25.0, 7.0]),
		([2258, 792], [51.125, 28.0, 7.125]),
		([561, 755], [6.375, 4.9375, 2.0]),
		([1313, 740], [8.0625, 5.375, 2.0]),
	]);
}

/// The sky mirrored in the evening, 19:00. Recording:
/// automation/3d-light/lane-sky-balls-clock-19-latitude-0/2026-12-20-142951-b34a01 (studio-automation, take 1 read). Needs
/// Roblox's default sky from an install.
#[ignore = "known failing: 5 of 8 differ: [1905,787] [6.1, 5.0, 12.7], Studio [8.4, 6.8, 15.7]; [1914,821] [9.0, 6.0, 17.2], Studio [12.9, 8.4, 23.0]"]
#[test]
fn surfaces_mirror_the_sky_of_the_evening() {
	THE_EVENING.shows(&[
		([1905, 787], [8.375, 6.8125, 15.6875]),
		([1914, 821], [12.9375, 8.375, 23.0]),
		([1913, 862], [13.8125, 8.0625, 29.0]),
		([1918, 899], [12.0, 7.0, 32.0]),
		([1612, 776], [9.0, 6.0, 18.75]),
		([2258, 792], [11.0, 6.0, 20.3125]),
		([561, 755], [2.0, 2.0, 4.0]),
		([1313, 740], [2.875, 2.0, 4.8125]),
	]);
}

/// The sky mirrored at midnight, 0:00. Recording:
/// automation/3d-light/lane-night-faces-balls/2026-12-20-124621-d0cae9 (studio-automation, take 1 read). Needs Roblox's
/// default sky from an install.
#[test]
fn surfaces_mirror_the_sky_of_midnight() {
	MIDNIGHT.shows(&[
		([1905, 787], [5.0, 5.9375, 6.0]),
		([1914, 821], [5.0, 5.625, 5.5]),
		([1913, 862], [4.0, 4.0, 4.0]),
		([1918, 899], [3.0, 3.0, 3.0]),
		([1612, 776], [3.0, 3.0, 3.0]),
		([2258, 792], [3.0, 3.0, 3.0]),
		([561, 755], [1.0, 1.0, 1.0]),
		([1313, 740], [2.0, 2.0, 2.0]),
	]);
}

/// The sky mirrored at dawn, 5:30. Recording:
/// automation/3d-light/lane-sky-balls-clock-5-5-latitude-0/2026-12-20-142208-8bc257 (studio-automation, take 1 read). Needs
/// Roblox's default sky from an install.
#[ignore = "known failing: 5 of 8 differ: [1905,787] [21.9, 19.3, 12.9], Studio [23.7, 21.1, 15.8]; [1914,821] [31.1, 22.6, 17.2], Studio [35.7, 25.3, 22.2]"]
#[test]
fn surfaces_mirror_the_sky_of_dawn() {
	DAWN.shows(&[
		([1905, 787], [23.6875, 21.125, 15.75]),
		([1914, 821], [35.6875, 25.3125, 22.25]),
		([1913, 862], [38.6875, 27.8125, 29.125]),
		([1918, 899], [30.125, 25.0, 31.625]),
		([1612, 776], [27.9375, 22.0625, 18.9375]),
		([2258, 792], [36.1875, 24.0, 20.3125]),
		([561, 755], [5.0, 4.0, 4.0]),
		([1313, 740], [6.0, 5.0, 4.8125]),
	]);
}

/// The sky mirrored as the sky brightens to daylight, 6:15. Recording:
/// automation/3d-light/lane-sky-balls-clock-6-25-latitude-0/2026-12-20-142324-836a9f (studio-automation, take 1 read). Needs
/// Roblox's default sky from an install.
#[ignore = "known failing: 3 of 8 differ: [1913,862] [33.6, 47.8, 68.2], Studio [34.3, 48.6, 71.5]; [1918,899] [26.7, 44.1, 71.8], Studio [25.9, 44.6, 74.0]"]
#[test]
fn surfaces_mirror_the_sky_of_sunrise() {
	SUNRISE.shows(&[
		([1905, 787], [24.4375, 42.8125, 56.6875]),
		([1914, 821], [32.5, 45.1875, 61.5625]),
		([1913, 862], [34.3125, 48.625, 71.5]),
		([1918, 899], [25.9375, 44.5625, 74.0]),
		([1612, 776], [27.8125, 44.25, 58.75]),
		([2258, 792], [37.5625, 49.125, 65.0625]),
		([561, 755], [4.0, 7.0625, 10.875]),
		([1313, 740], [5.0, 8.25, 12.1875]),
	]);
}
