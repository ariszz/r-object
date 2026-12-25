// parity-page: doc-tests area=world-gui
//! The names over humanoids' heads a player sees, against Roblox's reference pages: which are drawn, from how far and behind what.
//! The places (fixtures/recorded/world-name-tags-*.rbxl, alike but for the local player's NameOcclusion) hold a local player, on the
//! team Red, whose Humanoid has NameDisplayDistance 40 and HealthDisplayDistance 60, its Head 3 studs behind the camera; hurt rigs in
//! the open at set distances from that Head; and behind a wall a player on the team Blue ("Enemy"), one on Red ("Friend") and a rig no player has
//! ("Nobody"). A name is text, which the tests' stand-in for r-interface does not draw, so these read what r-object's view draws of
//! each tag instead of a picture.

use super::recorded_scenes::{Shot, name_tags};
use crate::scene::guis::TagPart;

const ENEMY_OCCLUSION: &str = "world-name-tags-enemy-occlusion";
const OCCLUDE_ALL: &str = "world-name-tags-occlude-all";
const NO_OCCLUSION: &str = "world-name-tags-no-occlusion";

/// What the view draws over the head of the humanoid in `model`: its name, its health bar.
fn tag(scene: &str, model: &str) -> (bool, bool) {
	let path = format!("Workspace.{model}.Humanoid");
	let tags = name_tags(scene, [0.0, 50.0, 0.0], [0.0, 50.0, -40.0], 70.0);
	let drawn = |parts: &[TagPart]| tags.iter().any(|(tag, part, opacity)| *tag == path && parts.contains(part) && *opacity > 0.0);
	(drawn(&[TagPart::Name, TagPart::NameAndBar]), drawn(&[TagPart::NameAndBar, TagPart::Bar, TagPart::BarFrame]))
}

fn named(scene: &str, model: &str) -> bool {
	tag(scene, model).0
}

/// Humanoid.DisplayDistanceType: "When set to Viewer, the humanoid sees the name/health of other humanoids within range of its own
/// NameDisplayDistance and HealthDisplayDistance." (Enum.HumanoidDisplayDistanceType.Viewer, Humanoid.NameDisplayDistance): within
/// the local player's 40 studs a name shows at 21 and none does at 51, 57 and 68, though each of those rigs' own
/// NameDisplayDistance is 100.
#[test]
fn a_player_sees_names_within_its_own_name_display_distance() {
	assert!(named(NO_OCCLUSION, "A1"), "21 studs away");
	for far in ["A3", "A4", "A5"] {
		assert!(!named(NO_OCCLUSION, far), "{far}, past 40 studs");
	}
}

/// Humanoid.HealthDisplayDistance: "Used in conjunction with the DisplayDistanceType property to control the distance from which a
/// humanoid's health bar can be seen.": hurt rigs show theirs within the local player's 60 studs, at 21, 51 and 57, and not at 68;
/// a Subject's own 20 and 100 show its bar at 14 and 78 studs and hide it at 30.
#[test]
fn a_health_bar_shows_within_the_health_display_distance() {
	for near in ["A1", "A3", "A4", "B1", "B3"] {
		assert!(tag(NO_OCCLUSION, near).1, "{near}");
	}
	for far in ["A5", "B2"] {
		assert!(!tag(NO_OCCLUSION, far).1, "{far}");
	}
}

/// Enum.HumanoidDisplayDistanceType.Subject (Humanoid.DisplayDistanceType): "the humanoid takes full control over its own name and
/// health display through its NameDisplayDistance and HealthDisplayDistance values", whatever the local player's Humanoid.NameDisplayDistance
/// (40): a Subject of 20 shows its name at 14 studs and not at 30, one of 100 shows it at 78.
#[test]
fn a_subjects_own_name_display_distance_shows_its_name() {
	assert!(named(NO_OCCLUSION, "B1"), "20, seen from 14 studs");
	assert!(!named(NO_OCCLUSION, "B2"), "20, seen from 30 studs");
	assert!(named(NO_OCCLUSION, "B3"), "100, seen from 78 studs");
}

/// Humanoid.DisplayDistanceType: "When set to None, the humanoid's name and health bar do not appear under any circumstances."
/// (Enum.HumanoidDisplayDistanceType.None): a hurt one 25 studs away, in the open and within the local player's distances, shows
/// neither.
#[test]
fn a_humanoid_of_no_display_distance_type_shows_no_tag() {
	for scene in [ENEMY_OCCLUSION, OCCLUDE_ALL, NO_OCCLUSION] {
		assert_eq!(tag(scene, "C1"), (false, false));
	}
}

/// Enum.NameOcclusion.EnemyOcclusion (Humanoid.NameOcclusion): "Occlude (hide) all enemy humanoid names": behind the wall the name
/// of the player on the other team is hidden and that of the one on the local player's team is not.
#[test]
fn enemy_occlusion_hides_an_enemys_name_behind_a_wall() {
	assert!(!named(ENEMY_OCCLUSION, "Enemy"));
	assert!(named(ENEMY_OCCLUSION, "Friend"));
}

/// Enum.NameOcclusion.OccludeAll (Humanoid.NameOcclusion): "Occlude (hide) all humanoid names": no name shows through the wall,
/// and one in the open does.
#[test]
fn occlude_all_hides_every_name_behind_a_wall() {
	for hidden in ["Enemy", "Friend", "Nobody"] {
		assert!(!named(OCCLUDE_ALL, hidden), "{hidden}");
	}
	assert!(named(OCCLUDE_ALL, "A1"));
}

/// Enum.NameOcclusion.NoOcclusion (Humanoid.NameOcclusion): "Do not occlude (hide) any humanoid names": all three show through the
/// wall.
#[test]
fn no_occlusion_shows_every_name_through_a_wall() {
	for shown in ["Enemy", "Friend", "Nobody"] {
		assert!(named(NO_OCCLUSION, shown), "{shown}");
	}
}

// The health bars' pixels against a client's: three players who joined a play session, the local one's client drawing at
// 2880 x 1620 and a display scale of 3 (studio-automation, Studio 0.751.0.7511587), the bars' points fixed on r-object's own picture
// before it ran. The tests' stand-in for r-interface fills a bar's Frames and draws no text, so the names are not compared here.
static ENEMY: Shot = Shot::installed(ENEMY_OCCLUSION, [0.0, 50.0, 0.0], [0.0, 50.0, -40.0], 70.0).with_gui_scale(3.0);
static ALL: Shot = Shot::installed(OCCLUDE_ALL, [0.0, 50.0, 0.0], [0.0, 50.0, -40.0], 70.0).with_gui_scale(3.0);
static NONE: Shot = Shot::installed(NO_OCCLUSION, [0.0, 50.0, 0.0], [0.0, 50.0, -40.0], 70.0).with_gui_scale(3.0);

/// Humanoid.HealthDisplayDistance under Enum.HumanoidDisplayDistanceType.Viewer: the bars of rigs 21 and 51 studs from a local
/// player who sees bars to 60, and none 68 studs off. Points, for each: two in the bar's inside, two in the strip its health
/// fills. Recording: automation/name-tags/world-name-tags/20261220T082631Z (NoOcclusion, take 1 of 2). Needs Roblox's default sky
/// from an install.
#[test]
fn a_viewers_health_display_distance_draws_as_recorded() {
	super::plain_frames::draw();
	NONE.shows(&[
		([850, 1000], [51.0, 51.0, 51.0]),
		([896, 1000], [51.0, 51.0, 51.0]),
		([743, 1000], [250.0, 235.0, 0.0]),
		([697, 1000], [250.0, 235.0, 0.0]),
		([826, 612], [52.0, 51.0, 51.0]),
		([861, 612], [52.0, 51.0, 51.0]),
		([744, 612], [250.0, 235.0, 0.0]),
		([709, 612], [250.0, 235.0, 0.0]),
		([1544, 575], [2.0, 2.0, 2.0]),
		([1569, 575], [2.0, 2.0, 2.0]),
		([1488, 575], [2.0, 2.0, 2.0]),
		([1463, 575], [2.0, 2.0, 2.0]),
	]);
}

/// Humanoid.HealthDisplayDistance: a bar 57 studs from a local player who sees bars to 60 is part way through its fade, each
/// piece of it faded on its own. Points, for each: two in the bar's inside, two in the strip its health fills. Recording:
/// automation/name-tags/world-name-tags/20261220T082631Z (NoOcclusion, take 1 of 2). Needs Roblox's default sky from an install.
#[test]
fn a_health_bar_fades_out_as_recorded() {
	super::plain_frames::draw();
	NONE.shows(&[
		([1296, 566], [25.0, 24.0, 24.0]),
		([1321, 566], [25.0, 24.0, 24.0]),
		([1240, 566], [128.0, 121.0, 13.0]),
		([1215, 566], [128.0, 121.0, 13.0]),
	]);
}

/// Enum.HumanoidDisplayDistanceType.Subject (Humanoid.DisplayDistanceType): a Subject's own Humanoid.HealthDisplayDistance, 20,
/// shows its bar at 14 studs and not at 30; one of 100 shows it at 78, past the local player's 60. Points, for each: two in the
/// bar's inside, two in the strip its health fills. Recording: automation/name-tags/world-name-tags/20261220T082631Z
/// (NoOcclusion, take 1 of 2). Needs Roblox's default sky from an install.
#[test]
fn a_subjects_health_bar_draws_as_recorded() {
	super::plain_frames::draw();
	NONE.shows(&[
		([1096, 1050], [51.0, 51.0, 51.0]),
		([1142, 1050], [51.0, 51.0, 51.0]),
		([989, 1050], [250.0, 235.0, 0.0]),
		([943, 1050], [250.0, 235.0, 0.0]),
		([1487, 1019], [1.0, 1.0, 1.0]),
		([1522, 1019], [1.0, 1.0, 1.0]),
		([1405, 1019], [1.0, 1.0, 1.0]),
		([1370, 1019], [1.0, 1.0, 1.0]),
		([946, 442], [52.0, 52.0, 52.0]),
		([971, 442], [52.0, 52.0, 52.0]),
		([890, 442], [250.0, 235.0, 0.0]),
		([865, 442], [250.0, 235.0, 0.0]),
	]);
}

/// Enum.HumanoidDisplayDistanceType.None (Humanoid.DisplayDistanceType): no bar over a hurt rig 25 studs away. Points, for each:
/// two in the bar's inside, two in the strip its health fills. Recording:
/// automation/name-tags/world-name-tags/20261220T082631Z (NoOcclusion, take 1 of 2). Needs Roblox's default sky from an install.
#[test]
fn a_humanoid_of_no_display_distance_type_draws_as_recorded() {
	super::plain_frames::draw();
	NONE.shows(&[
		([330, 1000], [2.0, 2.0, 2.0]),
		([365, 1000], [2.0, 2.0, 2.0]),
		([248, 1000], [2.0, 2.0, 2.0]),
		([213, 1000], [2.0, 2.0, 2.0]),
	]);
}

/// Enum.NameOcclusion.EnemyOcclusion (Humanoid.NameOcclusion): behind the wall the bar of the player on the local player's team
/// shows; that of the one on the other team does not, nor that of a rig no player has. Points, for each: two in the bar's
/// inside, two in the strip its health fills. Recording: automation/name-tags/world-name-tags/20261220T082631Z (EnemyOcclusion,
/// take 1 of 2). Needs Roblox's default sky from an install.
#[test]
fn enemy_occlusion_draws_as_recorded() {
	super::plain_frames::draw();
	ENEMY.shows(&[
		([2197, 740], [51.0, 50.0, 50.0]),
		([2232, 740], [51.0, 50.0, 50.0]),
		([2115, 740], [250.0, 235.0, 0.0]),
		([2080, 740], [250.0, 235.0, 0.0]),
		([1855, 740], [0.0, 0.0, 0.0]),
		([1890, 740], [0.0, 0.0, 0.0]),
		([1773, 740], [1.0, 1.0, 1.0]),
		([1738, 740], [1.0, 1.0, 1.0]),
		([2539, 740], [0.0, 0.0, 0.0]),
		([2574, 740], [0.0, 0.0, 0.0]),
		([2457, 740], [0.0, 0.0, 0.0]),
		([2422, 740], [0.0, 0.0, 0.0]),
	]);
}

/// Enum.NameOcclusion.OccludeAll (Humanoid.NameOcclusion): no bar shows through the wall. Points, for each: two in the bar's
/// inside, two in the strip its health fills. Recording: automation/name-tags/world-name-tags/20261220T082631Z (OccludeAll, take
/// 1 of 2). Needs Roblox's default sky from an install.
#[test]
fn occlude_all_draws_as_recorded() {
	super::plain_frames::draw();
	ALL.shows(&[
		([2197, 740], [0.0, 0.0, 0.0]),
		([2232, 740], [0.0, 0.0, 0.0]),
		([2115, 740], [0.0, 0.0, 0.0]),
		([2080, 740], [0.0, 0.0, 0.0]),
		([1855, 740], [0.0, 0.0, 0.0]),
		([1890, 740], [0.0, 0.0, 0.0]),
		([1773, 740], [1.0, 1.0, 1.0]),
		([1738, 740], [1.0, 1.0, 1.0]),
		([2539, 740], [0.0, 0.0, 0.0]),
		([2574, 740], [0.0, 0.0, 0.0]),
		([2457, 740], [0.0, 0.0, 0.0]),
		([2422, 740], [0.0, 0.0, 0.0]),
	]);
}

/// Enum.NameOcclusion.NoOcclusion (Humanoid.NameOcclusion): all three bars show through the wall. Points, for each: two in the
/// bar's inside, two in the strip its health fills. Recording: automation/name-tags/world-name-tags/20261220T082631Z
/// (NoOcclusion, take 1 of 2). Needs Roblox's default sky from an install.
#[test]
fn no_occlusion_draws_as_recorded() {
	super::plain_frames::draw();
	NONE.shows(&[
		([2197, 740], [51.0, 50.0, 50.0]),
		([2232, 740], [51.0, 50.0, 50.0]),
		([2115, 740], [250.0, 235.0, 0.0]),
		([2080, 740], [250.0, 235.0, 0.0]),
		([1855, 740], [51.0, 50.0, 50.0]),
		([1890, 740], [51.0, 50.0, 50.0]),
		([1773, 740], [250.0, 235.0, 0.0]),
		([1738, 740], [250.0, 235.0, 0.0]),
		([2539, 740], [51.0, 50.0, 50.0]),
		([2574, 740], [51.0, 50.0, 50.0]),
		([2457, 740], [250.0, 235.0, 0.0]),
		([2422, 740], [250.0, 235.0, 0.0]),
	]);
}

static FADE: Shot = Shot::installed("world-name-tags-fade", [0.0, 50.0, 0.0], [0.0, 50.0, -40.0], 70.0).with_gui_scale(3.0);

/// Humanoid.HealthDisplayDistance: how far through its fade a bar is goes by the distance from the local player's Head to the point
/// 1.5 studs over the other's, not to that head nor from the player's root: the player lies on its side and sees bars to 60, and six
/// rigs whose heads are 57 studs from its own stand ahead, left, right, above, below and above to the right. Points, for each: the
/// bar's inside, the strip its health fills, the wall beside it; fixed, with each rule's levels, before the recording ran.
/// Recording: automation/name-tags/name-tag-fade/20261220T105722Z (take 1 of 2). Needs Roblox's default sky from an install.
#[test]
fn a_bars_fade_goes_by_the_point_over_the_head_as_recorded() {
	super::plain_frames::draw();
	FADE.shows(&[
		([1489, 787], [26.0, 25.0, 25.0]),
		([1400, 787], [138.0, 130.0, 13.0]),
		([1551, 787], [1.0, 1.0, 1.0]),
		([724, 781], [26.0, 26.0, 26.0]),
		([634, 781], [138.0, 130.0, 13.0]),
		([786, 781], [2.0, 2.0, 2.0]),
		([2254, 781], [26.0, 25.0, 25.0]),
		([2164, 781], [138.0, 130.0, 13.0]),
		([2316, 781], [1.0, 1.0, 1.0]),
		([1489, 269], [22.0, 22.0, 22.0]),
		([1400, 269], [114.0, 107.0, 13.0]),
		([1551, 269], [2.0, 2.0, 2.0]),
		([1489, 1299], [31.0, 31.0, 31.0]),
		([1400, 1299], [162.0, 153.0, 13.0]),
		([1551, 1299], [1.0, 1.0, 1.0]),
		([1981, 339], [22.0, 22.0, 22.0]),
		([1892, 339], [117.0, 111.0, 13.0]),
		([2043, 339], [1.0, 1.0, 1.0]),
	]);
}
