// node --test tools/parity-page/installed.test.mjs: r-object's cases that need a Roblox install (installed.mjs is the same file in
// r-interface, whose own tests cover it; these hold r-object's use of it)
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { modules, named as unplayed, records, testModules, toRun } from './check-installed.mjs';
import { NEEDS_SKY, installCase, needsInstall, readScored, sourceTests } from './collect.mjs';
import { INSTALLED_FILE, NEEDS, OUT_OF_DATE, installedGroup, loadInstalled, readInstalled, withInstalled } from './installed.mjs';
import { SOURCES, groupId, sourcesOf } from './installed-sources.mjs';
import { reasonText } from './states.mjs';

const REPO = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const FILE = `//! Recorded scenes.
static SUNLIT: Shot = Shot::installed("sunlit", [0.0; 3], [0.0; 3], 50.0);
static LAMPLIT: Shot = Shot::new("lamplit", [0.0; 3], [0.0; 3], 50.0);

/// Decides "a". Points: its top. ${NEEDS_SKY}
#[test]
fn sunlit_a() {
	SUNLIT.shows(&[]);
}

/// Decides "b". Judged by its faces. ${NEEDS_SKY}
#[test]
fn sunlit_b() {
	shows_faces(&SUNLIT, "b");
}

/// Decides "c". Points: its top.
#[test]
fn lamplit_c() {
	LAMPLIT.shows(&[]);
}
`;
const [SUNLIT_A, SUNLIT_B, LAMPLIT_C] = sourceTests(FILE);
const PATH = 'crates/r-object/src/render/recorded_x_tests.rs';
const named = (t) => ({ name: t.fn.replaceAll('_', ' '), path: PATH, line: t.line });

test('a test needs an install exactly when its scene is made with Shot::installed, and its comment must say so', () => {
	assert.deepEqual([SUNLIT_A, SUNLIT_B, LAMPLIT_C].map((t) => needsInstall(t, FILE)), [true, true, false]);
	// a comparison that would be skipped unannounced, and an announcement nothing stands behind
	assert.throws(() => needsInstall({ ...SUNLIT_A, doc: 'Decides "a".' }, FILE), /does not say/);
	assert.throws(() => needsInstall({ ...LAMPLIT_C, doc: `Decides "c". ${NEEDS_SKY}` }, FILE), /reads no scene made with Shot::installed/);
	assert.throws(() => needsInstall({ ...SUNLIT_A, body: 'fn sunlit_a() {\n\tOTHER.shows(&[]);\n}' }, FILE), /neither Shot::new nor Shot::installed/);
	// a test of no recorded scene needs none
	assert.equal(needsInstall({ fn: 'plain', doc: 'Part.Size', body: 'fn plain() {\n\tassert!(true);\n}' }, FILE), false);
});

test('a scene seen through the Camera its place file holds needs an install like any scene lit by the default sky', () => {
	const file = `static THROUGH: Shot = Shot::installed_through_its_camera("lens");\n\n/// Decides "d". ${NEEDS_SKY}\n#[test]\nfn lens_d() {\n\tTHROUGH.shows(&[]);\n}\n`;
	const [lens] = sourceTests(file);
	assert.equal(needsInstall(lens, file), true);
	assert.throws(() => needsInstall({ ...lens, doc: 'Decides "d".' }, file), /does not say/);
	// so check-installed runs the module that holds it
	const root = mkdtempSync(join(tmpdir(), 'installed-through-'));
	try {
		mkdirSync(join(root, 'crates/r-object/src/render'), { recursive: true });
		writeFileSync(join(root, 'crates/r-object/src/render/lens_tests.rs'), file);
		assert.deepEqual(modules(root, [['render::lens_tests', 'render/lens_tests.rs', 'camera']]), ['render::lens_tests']);
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
});

test('a scene of many pictures needs an install as the function that makes its shots does', () => {
	const file = (made) => `const fn smoke_shot(draw: u64) -> Shot {\n\tShot::${made}("smoke", [0.0; 3], [0.0; 3], 50.0).with_draw(draw)\n}\n\nstatic SMOKE: Drawn = Drawn::new(draws!(smoke_shot), &["f"]);\n\n/// Decides "f". ${NEEDS_SKY}\n#[test]\nfn smoke_f() {\n\tSMOKE.shows_cell("f");\n}\n`;
	const [smoke] = sourceTests(file('installed'));
	assert.equal(needsInstall(smoke, file('installed')), true);
	assert.throws(() => needsInstall({ ...smoke, doc: 'Decides "f".' }, file('installed')), /does not say/);
	assert.throws(() => needsInstall(smoke, file('new')), /reads no scene made with Shot::installed/);
	assert.throws(() => needsInstall(smoke, file('installed').replace('draws!(smoke_shot)', 'draws!(other_shot)')), /neither Shot::new nor Shot::installed/);
});

test('a moving scene, read as an average over time, patterns or places, needs an install like any scene lit by the default sky', () => {
	for (const reads of ['shows_on_average(&[])', 'shows_over_patterns(&BALLS, 0, [])', 'shows_from_places(&PLACES, &[])']) {
		const file = (made) => `static CLOUDS: Shot = Shot::${made}("clouds", [0.0, 3.0, 0.0], [0.0, 20.0, -35.0], 70.0);\n\n/// Decides "g". ${NEEDS_SKY}\n#[test]\nfn clouds_g() {\n\tCLOUDS.${reads};\n}\n`;
		const [clouds] = sourceTests(file('installed'));
		assert.equal(needsInstall(clouds, file('installed')), true);
		assert.throws(() => needsInstall({ ...clouds, doc: 'Decides "g".' }, file('installed')), /does not say/);
		assert.throws(() => needsInstall(clouds, file('new')), /reads no scene made with Shot::installed/);
	}
});

test('a scene drawn at a GUI scale of its own needs an install like any scene lit by the default sky', () => {
	const file = `static SCALED: Shot = Shot::installed("tags", [0.0, 50.0, 0.0], [0.0, 50.0, -40.0], 70.0).with_gui_scale(3.0);\n\n/// Decides "e". ${NEEDS_SKY}\n#[test]\nfn tags_e() {\n\tSCALED.shows(&[]);\n}\n`;
	const [tags] = sourceTests(file);
	assert.equal(needsInstall(tags, file), true);
	assert.throws(() => needsInstall({ ...tags, doc: 'Decides "e".' }, file), /does not say/);
	const root = mkdtempSync(join(tmpdir(), 'installed-scaled-'));
	try {
		mkdirSync(join(root, 'crates/r-object/src/render'), { recursive: true });
		writeFileSync(join(root, 'crates/r-object/src/render/tags_tests.rs'), file);
		assert.deepEqual(modules(root, [['render::tags_tests', 'render/tags_tests.rs', 'world-gui']]), ['render::tags_tests']);
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
});

test('a scene needs an install whichever comparison reads it: all of its points, all but one, or over several starts', () => {
	for (const reads of ['shows(&[])', 'shows_but_one(&[], OPEN, 2.3)', 'judged_over_starts(judge)']) {
		const file = (made) => `static CARPET: Shot = Shot::${made}("carpet", [0.0, 3.0, 0.0], [0.0, 20.0, -35.0], 70.0);\n\n/// Decides "g". ${NEEDS_SKY}\n#[test]\nfn carpet_g() {\n\tCARPET.${reads};\n}\n`;
		const [carpet] = sourceTests(file('installed'));
		assert.equal(needsInstall(carpet, file('installed')), true, reads);
		assert.throws(() => needsInstall(carpet, file('new')), /reads no scene made with Shot::installed/, reads);
	}
});

test('without a comparison a passing test is not run, never a match; with one it is what the comparison found', () => {
	const at = (t, pass, worst) => ({ path: `C:/checkout/${PATH}`, line: t.line + 1, pass, worst });
	const blind = installCase(named(SUNLIT_A), SUNLIT_A, 'ok', null);
	assert.deepEqual([blind.ok, blind.needs, blind.not_run], [false, NEEDS, true]);
	// (another test's comparison is not this one's)
	assert.equal(installCase(named(SUNLIT_A), SUNLIT_A, 'ok', [at(SUNLIT_B, true, 0.5)]).not_run, true);
	const seen = installCase(named(SUNLIT_A), SUNLIT_A, 'ok', [at(SUNLIT_A, true, 1.25)]);
	assert.deepEqual([seen.ok, seen.needs, seen.not_run, seen.numbers], [true, NEEDS, undefined, { largest_difference: 1.25 }]);
	const off = installCase(named(SUNLIT_A), SUNLIT_A, 'failed', [at(SUNLIT_A, false, 9)]);
	assert.deepEqual([off.ok, off.not_run, off.numbers], [false, undefined, { largest_difference: 9 }]);
	assert.equal(off.note, "Some of its pixels are up to 9 of 255 from Roblox's.");
	// a test that fails where nothing was compared (CI: a crash) is a failure, which no record answers
	const crashed = installCase(named(SUNLIT_A), SUNLIT_A, 'failed', null);
	assert.deepEqual([crashed.ok, crashed.not_run, crashed.note], [false, undefined, undefined]);
});

test('a test crate records the comparison against the source it shares with r-object', () => {
	const dir = mkdtempSync(join(tmpdir(), 'r-object-scored-test-'));
	try {
		const path = PATH.replace('crates/', 'crates/r-object-tests-recorded/../');
		const win = path.replaceAll('/', '\\');
		writeFileSync(join(dir, 'scored-1.tsv'), `${path}\t${SUNLIT_A.line}\tpass\t0.125\n${win}\t${SUNLIT_B.line}\tfail\t7.500\n`);
		const scored = readScored(dir);
		const seen = installCase(named(SUNLIT_A), SUNLIT_A, 'ok', scored);
		const off = installCase(named(SUNLIT_B), SUNLIT_B, 'ok', scored);
		assert.deepEqual([seen.ok, seen.numbers], [true, { largest_difference: 0.125 }]);
		assert.deepEqual([off.ok, off.numbers], [false, { largest_difference: 7.5 }]);
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});

test('the comparisons a run wrote are read as written, and anything else is refused', () => {
	const dir = mkdtempSync(join(tmpdir(), 'r-object-scored-test-'));
	try {
		writeFileSync(join(dir, 'scored-1.tsv'), `crates\\r-object\\src\\render\\a.rs\t12\tpass\t0.125\ncrates/r-object/src/render/a.rs\t20\tfail\t7.500\n`);
		writeFileSync(join(dir, 'other.txt'), 'not a record');
		assert.deepEqual(readScored(dir), [{ path: 'crates/r-object/src/render/a.rs', line: 12, pass: true, worst: 0.125 }, { path: 'crates/r-object/src/render/a.rs', line: 20, pass: false, worst: 7.5 }]);
		writeFileSync(join(dir, 'scored-2.tsv'), 'a.rs\t3\tok\t1\n');
		assert.throws(() => readScored(dir), /not a comparison/);
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});

// A checkout holding every source, and the record of a run in it: `body(root, id, record)`
function checkout(body) {
	const root = mkdtempSync(join(tmpdir(), 'r-object-installed-test-'));
	const put = (path, text) => {
		mkdirSync(dirname(join(root, path)), { recursive: true });
		writeFileSync(join(root, path), text);
	};
	try {
		for (const { path } of SOURCES) put(/\.\w+$/.test(path) ? path : `${path}/a.txt`, `${path}\n`);
		put('crates/r-object/src/render/mesh.rs', 'fn draw() {}\n');
		put('fixtures/recorded/scene.rbxl', 'a scene\n');
		const id = groupId('materials');
		const ran = { passing: [{ name: 'sunlit a', needs: NEEDS, numbers: { largest_difference: 1.25 } }], failing: [{ name: 'sunlit b', needs: NEEDS, note: 'Some of its pixels are up to 9 of 255 from Roblox\'s.', numbers: { largest_difference: 9 } }] };
		const group = installedGroup(id, ran, { root, commit: 'b'.repeat(40), pins: {}, studio: '0.751.630.7511057', date: '2026-12-18', sources: SOURCES });
		put(INSTALLED_FILE, JSON.stringify({ schema: 1, repo: 'r-object', groups: { [id]: group } }));
		body(root, id, put);
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
}
const load = (root) => loadInstalled({ root, pins: {}, sources: sourcesOf() });

test('a recorded run counts its cases, each with its numbers, where CI could not run them', () => {
	checkout((root, id) => {
		const installed = load(root);
		assert.deepEqual([Object.keys(installed.groups), installed.stale], [[id], []]);
		assert.deepEqual(installed.groups[id].cases, { 'sunlit a': { result: 'pass', numbers: { largest_difference: 1.25 } }, 'sunlit b': { result: 'fail', note: 'Some of its pixels are up to 9 of 255 from Roblox\'s.', numbers: { largest_difference: 9 } } });
		const ci = { name: 'Materials', total: 3, match: 1, passing: [{ name: 'lamplit c' }], failing: [installCase(named(SUNLIT_A), SUNLIT_A, 'ok', null), installCase(named(SUNLIT_B), SUNLIT_B, 'ok', null)].map(({ ok, ...c }) => c) };
		const page = withInstalled(ci, id, installed);
		assert.deepEqual([page.total, page.match, page.passing.map((c) => c.name), page.failing.map((c) => c.name)], [3, 2, ['lamplit c', 'sunlit a'], ['sunlit b']]);
		assert.deepEqual(page.passing[1].installed, { studio: '0.751.630.7511057', date: '2026-12-18', commit: 'b'.repeat(40) });
		assert.equal(page.failing[0].note, 'Some of its pixels are up to 9 of 255 from Roblox\'s.');
		assert.deepEqual(page.failing[0].installed, page.passing[1].installed);
		// a test that failed in CI keeps its failure, whatever the record says
		const crashed = withInstalled({ ...ci, failing: [{ ...installCase(named(SUNLIT_A), SUNLIT_A, 'failed', null) }] }, id, installed);
		assert.deepEqual([crashed.match, crashed.failing[0].note], [1, undefined]);
	});
});

test('a change to the code a case runs through, or to a recorded scene, puts the run out of date', () => {
	for (const [path, text] of [['crates/r-object/src/render/mesh.rs', 'fn draw() { /* otherwise */ }\n'], ['fixtures/recorded/scene.rbxl', 'another scene\n'], ['crates/r-object/shaders/a.txt', 'another shader\n'], ['crates/r-object-assets/src/new.rs', 'fn fetch() {}\n']]) {
		checkout((root, id, put) => {
			assert.deepEqual(load(root).stale, []);
			put(path, text);
			const { groups, stale } = load(root);
			assert.deepEqual([Object.keys(groups), stale.map((s) => s.group), stale[0].cases], [[], [id], ['sunlit a', 'sunlit b']], path);
			assert.match(stale[0].why, new RegExp(`^${SOURCES.find((s) => path.startsWith(s.path)).path} changed$`), path);
			// (and its cases aren't measured again: in the total, no match and no miss, saying why)
			const ci = { name: 'Materials', total: 1, match: 0, passing: [], failing: [{ name: 'sunlit a', needs: NEEDS, not_run: true, note: reasonText('notMeasured', 'needs-roblox') }] };
			const page = withInstalled(ci, id, { groups, stale });
			assert.deepEqual([page.match, page.total, page.failing], [0, 1, []]);
			assert.deepEqual(page.notMeasured, [{ name: 'sunlit a', reason: 'needs-roblox', note: OUT_OF_DATE }]);
		});
	}
	// what no case runs through changes nothing
	checkout((root, id, put) => {
		put('docs/rendering.md', 'words\n');
		assert.deepEqual(load(root).stale, []);
	});
});

test('the command runs the groups with no current record, every one, or the one asked for', () => {
	const ids = ['documented-materials', 'documented-parts'];
	const installed = { groups: { 'documented-materials': {} }, stale: [] };
	assert.deepEqual(toRun(installed, ids), ['documented-parts']);
	assert.deepEqual(toRun(installed, ids, { all: true }), ids);
	assert.deepEqual(toRun(installed, ids, { only: 'documented-materials' }), ['documented-materials']);
	assert.throws(() => toRun(installed, ids, { only: 'documented-sky' }), /no group documented-sky/);
});

test('the command finds a group for every test that needs an install before any has run, so a record out of date is made again', () => {
	const needing = modules(REPO);
	const wanted = testModules(REPO).filter(([module]) => needing.includes(module)).flatMap(([, file]) => {
		const source = readFileSync(join(REPO, 'crates/r-object/src', file), 'utf8');
		return sourceTests(source).filter((t) => !t.ignore && needsInstall(t, source)).map((t) => t.fn.replaceAll('_', ' '));
	});
	const found = Object.values(records(unplayed(REPO), null)).flatMap((g) => [...g.failing, ...g.passing]);
	assert.ok(wanted.length > 0);
	assert.deepEqual(found.map((c) => c.name).sort(), wanted.sort());
	assert.ok(found.every((c) => c.needs === NEEDS && c.not_run === true));
});

test("r-object's sources exist, and every test of its recorded scenes says what its scene needs", () => {
	for (const { path } of SOURCES) assert.ok(existsSync(join(REPO, path)), path);
	const needing = modules(REPO);
	for (const [module, file] of testModules(REPO)) {
		const source = readFileSync(join(REPO, 'crates/r-object/src', file), 'utf8');
		const needs = sourceTests(source).filter((t) => needsInstall(t, source));
		assert.equal(needs.length > 0, needing.includes(module), module);
	}
});

test("a recorded run's commit is one this checkout comes from", (t) => {
	const installed = readInstalled(REPO);
	if (!installed) return t.skip(`no ${INSTALLED_FILE} yet`);
	const git = (...args) => execFileSync('git', ['-C', REPO, ...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
	for (const [id, group] of Object.entries(installed.groups)) {
		// (the published repository's commits have other names: there the sources' digests alone say whether a run is current)
		try { git('cat-file', '-e', `${group.commit}^{commit}`); } catch { continue; }
		assert.doesNotThrow(() => git('merge-base', '--is-ancestor', group.commit, 'HEAD'), `${id}: ${group.commit} is no ancestor of HEAD`);
	}
});
