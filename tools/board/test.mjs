// Tests of the scene board's page data (page.mjs) and its place in r-object's parity data: node --test tools/board/test.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { collect, docTests, measuredGroup, measuredModules, quoted, quotes, sourceTests } from '../parity-page/collect.mjs';
import { renderSite, renderSummarySvg, validate, validateResults } from '../parity-page/render.mjs';
import { ALLOWED_SOURCES, boardCategory, caseResults, isClose, percent } from './page.mjs';

const frame = (group, name, side) => ({ src: `${group}/${name}.${side}.webp`, caption: side, width: 640, height: 360 });

function scene(group, name, scores) {
	return {
		group, name, key: `${group}-${name}`, takes: 2, size: [640, 360], quality: 21,
		clientShare: 0, clientMax: 0, pastShare: 0, pastPixels: 0, maxDiff: 1, maxPast: 0, tiles: { size: 64, count: 66, crowded: 0, far: 0 },
		status: 'matches', frames: [frame(group, name, 'client')], ...scores,
	};
}

// tiles that fail the count test, the distance test or both
const crowded = { size: 64, count: 66, crowded: 3, far: 0, mostPast: [212, 37.5] };
const far = { size: 64, count: 66, crowded: 0, far: 2, furthest: [6.4, 3.1] };
const both = { size: 64, count: 66, crowded: 1, far: 5, mostPast: [40, 16], furthest: [9.25, 2] };

function board(cases) {
	return {
		schema: 1, r_object: '0123456789abcdef0123456789abcdef01234567', measured: '2026-12-08T12:00:00Z',
		client: { build: '0.747.0.7471481', studio: 'Roblox Studio 0.747.0.7471481', source: ALLOWED_SOURCES[0] }, rule: 'The rule.',
		groups: [{ id: 'shapes', title: 'Part shapes' }, { id: 'mesh-parts', title: 'Mesh parts' }],
		cases,
	};
}

test('a share reads as a percentage with two significant digits', () => {
	assert.equal(percent(0), '0%');
	assert.equal(percent(0.001636), '0.16%');
	assert.equal(percent(0.31806), '32%');
	assert.equal(percent(0.000004), '0.0004%');
	assert.equal(percent(1), '100%');
});

test('a matching scene has three results and no differing ones', () => {
	const r = caseResults(scene('shapes', 'block', { clientShare: 0.0012 }));
	assert.equal(r.lines.length, 3);
	assert.deepEqual(r.differ, []);
	assert.match(r.lines[0], /640 x 360/);
	assert.match(r.lines[1], /in every 64 px square: at most 16, plus 3 for each pixel around it that differs between Roblox's recordings/);
	assert.match(r.lines[2], /at most 2 of 255, plus 1\.5 times the distance between Roblox's recordings/);
	assert.equal(r.frames.length, 1);
});

test('a scene that differs shows r-object\'s figure in place of each check it fails', () => {
	const count = caseResults(scene('shapes', 'a', { status: 'differs', tiles: crowded }));
	assert.deepEqual(count.differ, [[1, 'Too many in 3 of 66 squares: up to 212, where 37 may be off']]);
	const distance = caseResults(scene('shapes', 'b', { status: 'differs', tiles: far }));
	assert.deepEqual(distance.differ, [[2, 'Too far in 2 of 66 squares: up to 6.4 of 255, where 3.1 is allowed']]);
	assert.deepEqual(caseResults(scene('shapes', 'c', { status: 'differs', tiles: both })).differ.map((d) => d[0]), [1, 2]);
});

test('a scene whose textures move is also judged by its textured parts\' figures, a fourth check', () => {
	const textures = { pictures: 22, outside: [] };
	const same = caseResults(scene('materials', 'a', { textures }));
	assert.deepEqual([same.lines.length, same.differ], [4, []]);
	assert.match(same.lines[3], /in 22 of Roblox's pictures/);
	const turned = caseResults(scene('materials', 'b', { status: 'differs', reason: 'on its textured parts, there is too much or too little fine detail', textures: { ...textures, outside: ['fine'] } }));
	assert.deepEqual(turned.differ, [[3, 'On its textured parts, it has too much or too little fine detail']]);
	assert.throws(() => caseResults(scene('materials', 'c', { reason: 'on its textured parts, x', textures: { ...textures, outside: ['fine'] } })), /checks say otherwise/);
});

test('a scene where the client varies is also judged by its windows\' fit, a fourth check', () => {
	const varying = { clientShare: 0.5, pastShare: 0.6 };
	const fits = caseResults(scene('materials', 'a', { ...varying, fit: { windows: 112, failing: 5, median: 0.9, worst: 1.4, own: 4 } }));
	assert.deepEqual(fits.differ, []);
	assert.equal(fits.lines.length, 4);
	assert.match(fits.lines[3], /at most 10% of 112 fit worse than 3 times the recordings' own fit plus 2 of 255/);
	const turned = caseResults(scene('materials', 'b', { ...varying, status: 'differs', fit: { windows: 112, failing: 2, median: 1.3, worst: 2, own: 4 } }));
	assert.deepEqual(turned.differ, [[3, '2 of 112 windows fit worse than that, and the middle one fits 1.3 times as badly as the recordings do']]);
	const local = caseResults(scene('materials', 'c', { ...varying, status: 'differs', fit: { windows: 112, failing: 12, median: 1, worst: 3, own: 4 } }));
	assert.deepEqual(local.differ.map((d) => d[0]), [3]);
	const tiles = caseResults(scene('materials', 'e', { ...varying, status: 'differs', tiles: far, fit: { windows: 112, failing: 0, median: 1, worst: 1, own: 4 } }));
	assert.deepEqual(tiles.differ.map((d) => d[0]), [2]);
	assert.throws(() => caseResults(scene('materials', 'd', { ...varying, fit: { windows: 112, failing: 12, median: 1, worst: 3, own: 4 } })), /checks say otherwise/);
});

test('a scene that differs for a reason of its own fails all three checks, with a sentence of the page\'s list', () => {
	const why = (reason) => caseResults(scene('shapes', 'a', { status: 'differs', reason, pastShare: undefined })).differ;
	assert.deepEqual(why('r-object drew nothing (render failed)'), [[0, 'r-object drew no picture'], [1, null], [2, null]]);
	assert.equal(why("untextured render: r-object's script stopped before the scene was finished: line 3")[0][1], 'r-object stopped before the scene was finished');
	const many = "the client's takes differ on many pixels for a reason other than texture placement (moving content, or content that differs between sessions), and r-object ";
	assert.match(why(`${many}differs from them outside those pixels too`)[0][1], /differs where Roblox's recordings agree/);
	// (a text that says the recordings can't judge it is no reason to differ: such a scene isn't measured)
	assert.throws(() => why("the client's takes differ on most pixels for a reason other than texture placement"), /no sentence for/);
	assert.throws(() => why('texture load unverified: nothing shows that its textures had loaded'), /no sentence for/);
	assert.throws(() => why('something new'), /no sentence for: add it to DIFFERS/);
});

test('a verdict its checks do not bear out is refused', () => {
	assert.throws(() => caseResults(scene('shapes', 'a', { status: 'differs', pastShare: 0.2 })), /checks say otherwise/);
	assert.throws(() => caseResults(scene('shapes', 'a', { tiles: crowded })), /checks say otherwise/);
});

test('the Scenes category counts each group and lists its scenes, and marks the close ones', () => {
	const { category, results } = boardCategory(board([
		scene('shapes', 'block'),
		scene('shapes', 'wedge', { status: 'differs', pastShare: 0.0004, within8: 0.9995, maxPast: 12, tiles: crowded }),
		scene('mesh-parts', 'tetra', { status: 'differs', pastShare: 0.3, tiles: both, near: false }),
	]));
	assert.equal(category.id, 'scenes');
	assert.deepEqual(category.groups.map((g) => [g.name, g.match, g.total]), [['Part shapes', 1, 2], ['Mesh parts', 0, 1]]);
	assert.deepEqual(category.groups[0].failing, [{ name: 'wedge', path: 'tools/board/groups/shapes.py', match: 2, total: 3, close: true }]);
	assert.deepEqual(category.groups[1].failing[0].path, 'tools/board/groups/mesh_parts.py');
	assert.equal(category.match, 'Scenes r-object draws the same as Roblox.');
	assert.equal(category.roblox, 'Roblox Studio 0.747');
	assert.match(category.how[0], /at quality level 21, and the two pictures are compared pixel by pixel\.$/);
	assert.equal(category.groups[1].failing[0].close, undefined);
	assert.match(category.how.at(-1), /^A scene is close when it misses that rule by too little to see\. .* at least 99\.9% of the pixels are within 8 of 255, and none is off by more than 32 /);
	assert.deepEqual(Object.keys(results), ['Part shapes', 'Mesh parts']);
});

test('a scene is close only when no part of it is far off, on average or in any pixel', () => {
	const close = { status: 'differs', pastShare: 0.05, within8: 0.999, maxPast: 32, tiles: crowded };
	const at = (change) => isClose(scene('shapes', 'a', { ...close, ...change }));
	assert.equal(at({}), true);
	assert.equal(at({ within8: 0.9989 }), false);
	assert.equal(at({ maxPast: 33 }), false);
	assert.equal(at({ tiles: both }), false);
	assert.equal(at({ tiles: undefined }), false);
	assert.equal(at({ within8: undefined }), false);
	assert.equal(at({ status: 'matches' }), false);
	assert.equal(at({ reason: 'r-object drew nothing (render failed)' }), false);
	assert.equal(at({ fit: { windows: 112, failing: 12, median: 1, worst: 3, own: 4 } }), false);
	assert.equal(at({ stars: { takes: [51, 55] } }), true);
	assert.equal(at({ stars: { takes: [51, 55], r_object: 90, checks: {}, outside: ['how many there are'] } }), false);
});

test('a scene whose textures no recording confirms is not measured: in the total and no match, so it never raises the share', () => {
	const scored = [scene('shapes', 'block'), scene('shapes', 'wedge', { status: 'differs', pastShare: 0.2, tiles: far })];
	const wood = { status: 'unchecked', reason: 'not recorded with checked textures', tiles: undefined, pastShare: undefined };
	const waiting = board([...scored, scene('shapes', 'wood', wood), scene('mesh-parts', 'slate', wood)]);
	waiting.columns = [{ id: 'scenes-stars', cases: [{ group: 'shapes', name: 'block', status: 'matches' }, { group: 'shapes', name: 'wood', status: 'unchecked' }] }];
	const { category, results, extra } = boardCategory(waiting);
	assert.deepEqual(category.groups.map((g) => [g.name, g.match, g.total, g.notMeasured.map((c) => [c.name, c.reason])]), [
		['Part shapes', 1, 3, [['wood', 'textures-unconfirmed']]],
		['Mesh parts', 0, 1, [['slate', 'textures-unconfirmed']]],
	]);
	assert.ok(category.groups.every((g) => !g.notApplicable), 'not outside the total, where it would leave the share');
	assert.deepEqual(Object.keys(results['Part shapes']), ['block', 'wedge']);
	assert.deepEqual(extra[0].groups.map((g) => [g.match, g.total, g.notMeasured.length]), [[1, 2, 1]]);
	const share = (cat) => cat.groups.reduce((n, g) => n + g.match, 0) / cat.groups.reduce((n, g) => n + g.total, 0);
	assert.equal(share(category), 1 / 4);
	assert.ok(share(category) < share(boardCategory(board(scored)).category));
});

test('the page says how often Roblox itself passes the rule, on the scenes held out of its calibration', () => {
	const tried = board([scene('shapes', 'block')]);
	tried.clientCheck = { take: 3, scored: 1037, matches: 1005, near: 9, heldOut: { scored: 512, matches: 493, near: 5 } };
	const said = (b) => boardCategory(b).category.how.find((p) => p.startsWith('We tried the rule on Roblox itself'));
	assert.match(said(tried), /matches in 493 of 512 scenes\.$/);
	delete tried.clientCheck.heldOut;
	assert.match(said(tried), /matches in 1,005 of 1,037 scenes\.$/);
	assert.equal(said(board([scene('shapes', 'block')])), undefined);
});

test('a scene the recordings cannot settle is not measured: in the total, with a reason of the list', () => {
	const { category, results } = boardCategory(board([
		scene('shapes', 'block'),
		scene('shapes', 'wedge', { status: 'differs', pastShare: 0.2, tiles: far }),
		scene('shapes', 'ball', { status: 'uncaptured', takes: 0 }),
		scene('shapes', 'cone', { status: 'uncaptured', takes: 1, reason: 'its second take is still to be recorded' }),
		scene('shapes', 'spin', { status: 'unsettled' }),
		scene('mesh-parts', 'slate', { status: 'varies', reason: 'the client\'s takes do not fit each other at any shift' }),
	]));
	assert.deepEqual(category.groups.map((g) => [g.name, g.match, g.failing.length, g.total]), [['Part shapes', 1, 1, 5], ['Mesh parts', 0, 0, 1]]);
	assert.deepEqual(category.groups[0].notMeasured, [
		{ name: 'ball', path: 'tools/board/groups/shapes.py', reason: 'no-recording' },
		{ name: 'cone', path: 'tools/board/groups/shapes.py', reason: 'one-recording' },
		{ name: 'spin', path: 'tools/board/groups/shapes.py', reason: 'recording-unclear' },
	]);
	assert.deepEqual(category.groups[1].notMeasured.map((u) => u.reason), ['recordings-disagree']);
	assert.deepEqual(Object.keys(results['Part shapes']), ['block', 'wedge']);
	assert.deepEqual(results['Mesh parts'], {});
	// (a status or a text the list doesn't have stops the collect: no other wording reaches the page)
	assert.throws(() => boardCategory(board([scene('shapes', 'block', { status: 'odd' })])), /status odd/);
	assert.throws(() => boardCategory(board([scene('shapes', 'block', { status: 'excluded', reason: 'waits for a better idea' })])), /has no reason for: add it to REASONS/);
});

test('every scene and reason of the board in this checkout has its words on the page', () => {
	const file = new URL('./board.json', import.meta.url);
	const real = JSON.parse(readFileSync(file, 'utf8'));
	const { category, extra } = boardCategory(real);
	assert.equal(category.groups.reduce((n, g) => n + g.total, 0), real.cases.length);
	assert.deepEqual(extra.map((c) => c.groups.reduce((n, g) => n + g.total, 0)), (real.columns ?? []).map((c) => c.cases.length));
	// (each scene of a column is one of the board's: the page says so)
	const names = new Set(real.cases.map((c) => `${c.group}/${c.name}`));
	for (const column of real.columns ?? []) assert.ok(column.cases.every((c) => names.has(`${c.group}/${c.name}`)), column.id);
});

// every test of the measured-rule and documented modules, passing
const allLogs = () => new Map([
	...measuredModules().map(([module]) => [`render::${module}::some_test`, 'ok']),
	...docTests().map(([module]) => [`${module}::some_test`, 'ok']),
]);

test('a board whose client is not an allowed source measures nothing: every scene stays in the total as not measured', () => {
	const old = board([scene('shapes', 'block'), scene('shapes', 'wedge', { status: 'differs', pastShare: 0.2, tiles: far }), scene('shapes', 'spin', { status: 'unsettled' })]);
	delete old.client.source;
	const { category, results } = boardCategory(old);
	assert.deepEqual(category.groups.map((g) => [g.name, g.match, g.total, g.failing.length]), [['Part shapes', 0, 3, 0]]);
	assert.deepEqual(category.groups[0].notMeasured.map((c) => c.reason), ['old-source', 'old-source', 'old-source']);
	const { data } = collect(allLogs(), { repo: 'o/r-object', commit: '0123456789abcdef0123456789abcdef01234567', board: old });
	assert.deepEqual(validate(data), []);
	assert.deepEqual(results, {});
	old.client.source = 'some-capture-tool';
	assert.equal(boardCategory(old).category.groups[0].match, 0);
	// (our own automation tool's frames score, and the page says what recorded them)
	old.client.source = 'studio-automation';
	const tool = boardCategory(old).category;
	assert.equal(tool.groups[0].match, 1);
	assert.ok(tool.how.some((p) => /our own automation tool/.test(p) && /injects code/.test(p)));
	old.client.source = 'studio-public-api';
	assert.ok(!boardCategory(old).category.how.some((p) => /automation/.test(p)));
	// (and of a board with two recorders it says it for the scenes the tool recorded alone)
	const two = board([scene('shapes', 'block'), scene('shapes', 'wedge', { client: 'tool' })]);
	two.otherClients = [{ id: 'tool', source: 'studio-automation' }];
	assert.ok(boardCategory(two).category.how.some((p) => /our own automation tool/.test(p)));
});

test('other rulings\' columns are categories of their own beside Scenes, with their own names and reasons', () => {
	const b = board([scene('shapes', 'block'), { group: 'shapes', name: 'few-stars', key: 'k2', size: [640, 360], quality: 21, status: 'excluded', reason: 'too few stars in view to tell a wrong sky from chance' },
		{ group: 'shapes', name: 'one-take', key: 'k3', size: [640, 360], quality: 21, takes: 1, status: 'uncaptured', reason: 'its second take is still to be recorded' }]);
	b.columns = [{ id: 'scenes-stars', name: 'Scenes: night sky, star statistics', match: 'Night scenes.', how: ['How.'], cases: [
		{ group: 'shapes', name: 'block', key: 'k1', status: 'matches' },
		{ group: 'shapes', name: 'night', key: 'k4', status: 'differs', reason: 'the takes\' stars disagree' },
		{ group: 'mesh-parts', name: 'sky', key: 'k5', status: 'excluded', reason: 'the client\'s takes disagree on texture detail' }] }];
	// (a withdrawn ruling's column stays in board.json with its results and is no category of the page)
	b.retiredColumns = [{ id: 'scenes-faces', name: 'Scenes: texture placement, face rule', match: 'Textured scenes.', how: ['How.'], retired: { date: '2026-12-18', reason: 'It overstated.' },
		cases: [{ group: 'shapes', name: 'block', key: 'k1', status: 'matches' }] }];
	const { category, extra } = boardCategory(b);
	assert.deepEqual(category.groups.map((g) => [g.name, g.match, g.total]), [['Part shapes', 1, 3]]);
	assert.deepEqual(category.groups[0].notMeasured.map((u) => u.reason), ['recording-unclear', 'one-recording']);
	assert.deepEqual(extra.map((c) => c.name), ['Night skies']);
	assert.deepEqual(extra[0].groups.map((g) => [g.name, g.match, g.failing.length, g.total]), [['Part shapes', 1, 1, 2], ['Mesh parts', 0, 0, 1]]);
	assert.equal(extra[0].groups[1].notMeasured[0].reason, 'recordings-disagree');
	assert.throws(() => boardCategory({ ...b, columns: [{ id: 'new', cases: [] }] }), /no name for the column new/);
	// (a night scene that is close is close in both categories)
	const night = scene('shapes', 'night', { status: 'differs', pastShare: 0.05, within8: 0.9995, maxPast: 20, tiles: crowded });
	const both = boardCategory({ ...b, cases: [...b.cases, night] });
	for (const c of [both.category, both.extra[0]]) assert.deepEqual(c.groups[0].failing.map((f) => [f.name, f.close]), [['night', true]], c.name);
	const { data, results } = collect(allLogs(), { repo: 'o/r-object', commit: '0123456789abcdef0123456789abcdef01234567', board: b });
	assert.deepEqual(data.categories.map((c) => c.id), ['documented', 'scenes', 'scenes-stars', 'rendering']);
	assert.deepEqual(validate(data), []);
	assert.deepEqual(validateResults(data, results), []);
});

test('a night scene has a check of its stars once its pixels pass, and says how they differ', () => {
	const checks = { 'how many there are': [0.4, 3.42], 'how large they are': [6.1, 5.54] };
	const night = (extra) => scene('shapes', 'block', { stars: { takes: [120, 118], r_object: 121, checks }, ...extra });
	const same = caseResults(night({}));
	assert.equal(same.lines.length, 4);
	assert.match(same.lines[3], /^The stars as a whole: /);
	assert.deepEqual(same.differ, []);
	const other = caseResults(night({ status: 'differs', near: false, reason: "r-object's stars differ from the client's in how large they are",
		stars: { takes: [120, 118], r_object: 121, checks, outside: ['how large they are'] } }));
	assert.deepEqual(other.differ, [[3, 'They differ in how large they are']]);
	// (a miss between the stars is one whatever they are: they were not compared)
	const rest = caseResults(scene('shapes', 'block', { status: 'differs', pastShare: 0.2, tiles: far, stars: { takes: [120, 118] } }));
	assert.equal(rest.lines.length, 3);
	assert.ok(rest.differ.length);
	const { category } = boardCategory(board([night({})]));
	assert.ok(category.how.some((p) => /A night scene matches when its stars and the rest of the picture both do\.$/.test(p)));
});

test('a night scene has one verdict: Night skies says of every scene what Scenes says', () => {
	const real = JSON.parse(readFileSync(new URL('./board.json', import.meta.url), 'utf8'));
	const { category, extra } = boardCategory(real);
	const said = (cat) => new Map(cat.groups.flatMap((g) => [...g.passing.map((c) => [c, 'matches']), ...g.failing.map((c) => [c, 'differs']), ...(g.notMeasured ?? []).map((c) => [c, c.reason])]
		.map(([c, verdict]) => [`${g.name}/${c.name}`, verdict])));
	const scenes = said(category);
	const nights = said(extra.find((c) => c.id === 'scenes-stars'));
	assert.ok(nights.size > 400);
	assert.deepEqual([...nights].filter(([name, verdict]) => scenes.get(name) !== verdict), []);
	// (and every scene judged by its stars is among them)
	const titles = new Map(real.groups.map((g) => [g.id, g.title]));
	assert.deepEqual(real.cases.filter((c) => c.stars && !nights.has(`${titles.get(c.group)}/${c.name}`)).map((c) => c.name), []);
});

test('a scene changed after it was recorded is not measured and has no pictures, whatever the board\'s client', () => {
	const changed = { group: 'shapes', name: 'wedge', size: [640, 360], quality: 21, status: 'stale', reason: 'stale: its maps were replaced' };
	const measured = board([scene('shapes', 'block'), changed]);
	const { category } = boardCategory(measured);
	assert.deepEqual(category.groups.map((g) => [g.name, g.match, g.total]), [['Part shapes', 1, 2]]);
	assert.deepEqual(category.groups[0].notMeasured, [{ name: 'wedge', path: 'tools/board/groups/shapes.py', reason: 'test-changed' }]);
	const { data, results } = collect(allLogs(), { repo: 'o/r-object', commit: '0123456789abcdef0123456789abcdef01234567', board: measured });
	assert.deepEqual(validate(data), []);
	assert.deepEqual(validateResults(data, results), []);
	delete measured.client.source;
	const unmeasured = boardCategory(measured).category.groups[0];
	assert.deepEqual([unmeasured.match, unmeasured.total], [0, 2]);
	assert.deepEqual(unmeasured.notMeasured.map((c) => [c.name, c.reason]), [['block', 'old-source'], ['wedge', 'old-source']]);
});

test('r-object\'s parity data puts the documented behaviour first, then the scenes, and passes the page\'s own checks', () => {
	const { data, results } = collect(allLogs(), {
		repo: 'o/r-object', commit: '0123456789abcdef0123456789abcdef01234567', measured: '2026-12-08T12:00:00Z',
		board: board([scene('shapes', 'block'), scene('shapes', 'wedge', {
			status: 'differs', pastShare: 0.2, tiles: crowded, frames: [frame('shapes', 'wedge', 'client'), frame('shapes', 'wedge', 'r-object')],
		})]),
	});
	assert.deepEqual(data.categories.map((c) => c.id), ['documented', 'scenes', 'rendering']);
	assert.deepEqual(validate(data), []);
	assert.deepEqual(validateResults(data, results), []);
	assert.equal(results.categories.scenes['Part shapes'].wedge.frames.length, 2);
});

test('a rule held to a recording from a source that is not allowed is not measured, whatever its test says: never left out of the total', () => {
	// (every module of the repository names an accepted recording, so the one that doesn't is made up)
	const old = "//! Fog against a Roblox 0.747 client's frames.\n\n/// Fog fades.\n#[test]\nfn some_test() {}\n";
	const read = (source) => measuredGroup('old_fog_tests', 'Fog', 'old_fog_tests.rs', source, new Map([['render::old_fog_tests::some_test', 'ok']])).group;
	assert.deepEqual([read(old).match, read(old).total, read(old).notMeasured.map((c) => c.reason)], [0, 1, ['old-source']]);
	assert.deepEqual([read(old.replace('frames.', 'frames (studio-automation).')).match, read(old.replace('frames.', 'frames (studio-automation).')).notMeasured], [1, undefined]);
	const { data } = collect(allLogs(), { repo: 'o/r-object', commit: '0123456789abcdef0123456789abcdef01234567' });
	const rules = data.categories.find((c) => c.id === 'rendering');
	// (each module's one test passes in these logs: it matches where the module names an accepted recording, else it isn't measured)
	assert.ok(rules.groups.every((g) => g.notApplicable === undefined && g.total === 1 && g.match + (g.notMeasured?.length ?? 0) === 1));
	assert.ok(rules.groups.every((g) => (g.notMeasured ?? []).every((c) => c.reason === 'old-source')));
	assert.deepEqual(validate(data), []);
});

test('every total is the matches, the ones that differ and the ones not measured, and the first page has the site\'s total', () => {
	const { data } = collect(allLogs(), { repo: 'o/r-object', commit: '0123456789abcdef0123456789abcdef01234567', board: board([scene('shapes', 'block'), scene('shapes', 'ball', { status: 'uncaptured', takes: 0 })]) });
	for (const g of data.categories.flatMap((c) => c.groups)) assert.equal(g.total, g.match + g.failing.length + (g.notMeasured?.length ?? 0), g.name);
	const outside = data.categories.flatMap((c) => c.groups).flatMap((g) => g.notApplicable ?? []);
	assert.equal(outside.length, JSON.parse(readFileSync(new URL('../parity-page/not-rendered.json', import.meta.url), 'utf8')).cases.length);
	const wrong = structuredClone(data);
	wrong.categories[1].groups[0].total--;
	assert.notDeepEqual(validate(wrong), []);
	const index = renderSite(data).find((p) => p.dir === '').html;
	assert.match(index, /<h1 class="name">r-object<\/h1>.*?<span class="share">[\d.]+%<\/span>/);
	assert.doesNotMatch(index, /data-prose|Since /);
	assert.match(renderSummarySvg(data), /Scenes 50(?:\.0)?% \(Matches 1, Differs 0, Not measured 1\)/);
});

test('without a board, r-object\'s parity data is the documented behaviour and the measured rules, with no results', () => {
	const { data, results } = collect(allLogs(), { repo: 'o/r-object', commit: '0123456789abcdef0123456789abcdef01234567' });
	assert.deepEqual(data.categories.map((c) => c.id), ['documented', 'rendering']);
	assert.deepEqual(validate(data), []);
	assert.equal(results, null);
});

test('a documented test stands for the members its doc comment quotes', () => {
	assert.deepEqual([...quoted('Atmosphere.Density: "how much" and Enum.Material.Neon, ParticleEmitter:Emit() and Trail:Clear')].sort(),
		['Atmosphere.Density', 'Material.Neon', 'ParticleEmitter:Emit()', 'Trail:Clear()']);
});

test('a test module\'s tests are read with their doc comment and the reason they are ignored', () => {
	const tests = sourceTests([
		'/// Sky.StarCount: "how many stars".',
		'#[test]',
		'fn stars_count() {}',
		'',
		'/// Beam.Segments: "pieces".',
		'#[test]',
		'#[ignore = "known failing: r-object draws 10 pieces"]',
		'fn beam_segments() {}',
	].join('\n'));
	assert.deepEqual(tests.map((t) => [t.fn, t.line, t.doc, t.ignore]), [
		['stars_count', 3, 'Sky.StarCount: "how many stars".', null],
		['beam_segments', 8, 'Beam.Segments: "pieces".', 'known failing: r-object draws 10 pieces'],
	]);
});

test('a documented sentence is covered only by a test that quotes six of its words in a row', () => {
	const rule = 'sets whether the sun moon and stars will render in the skybox';
	assert.ok(quotes(' sky celestialbodiesshown sets whether the sun moon and stars will render ', rule));
	assert.ok(!quotes(' the sun moon and stars ', rule));
	assert.ok(quotes(' defaults to 21 ', 'defaults to 21'));
});
