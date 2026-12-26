#!/usr/bin/env node
// r-object's parity data for the parity page (README.md here), from the libtest logs CI's library test jobs wrote with
// R_OBJECT_TEST_LOG_DIR set (tools/ci/test-shard.mjs: one `ok <test>` / `failed <test>` / `ignored <test>` line per test),
// or from the output of a plain `cargo test` run (`test <test> ... ok`).
//
//   node tools/parity-page/collect.mjs --logs <dir> --out <parity.json> [--board <board.json> --results <results.json>]
//     [--repo <owner/name>] [--commit <sha>] [--scored <dir>]
//
// Every case ends in one of the page's states, and one that isn't measured or doesn't apply gives a reason from states.mjs's list
// (FORMAT.md). The categories:
//
// Documented behaviour: what Roblox's API reference documents about the classes r-object draws (documented.json, from documented.py),
// each property, enum item and method a case, and the Studio recordings still to be made (probes.json); the tests of DOC_TESTS and the
// doc-tests markers, whose expected values come from the docs or from a recording of an unmodified Studio through its public API or one
// maintainers made with our own automation tool, match the members they quote when they pass. Scenes and Night skies: the scene board's
// (tools/board/README.md), from --board. Rendering rules: the render tests of MODULES and the measured-rules markers, held to a Roblox
// client's frames; a module counts as measured only when its frames are a Studio recording (its header names studio-harness, or
// studio-automation for our own automation tool's).
// --repo and --commit default to CI's GITHUB_REPOSITORY and GITHUB_SHA.
// A test of a scene lit by Roblox's default sky compares nothing on a machine without a Roblox install (CI): its case is counted
// from data/parity/installed.json, the record of a run on a PC that has one (installed.mjs, check-installed.mjs). --scored names the
// folder such a run wrote its comparisons to (R_OBJECT_INSTALLED_RECORD), for check-installed.mjs.
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, posix, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { boardCategory } from '../board/page.mjs';
import { NEEDS, loadInstalled, withInstalled } from './installed.mjs';
import { exportedText, groupId, ruleGroupId, sourcesOf } from './installed-sources.mjs';
import { SCHEMA } from './render.mjs';
import { NOT_APPLICABLE, automationNote, notApplicable, notMeasured, parseNotMeasured, reasonText } from './states.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const SRC = 'crates/r-object/src';
const HERE = 'tools/parity-page';

// A test module joins the page by a marker in the comments at the top of its own file, so that lanes adding modules at the same
// time never edit one shared line (README.md "Adding a test module"):
//
//   // parity-page: doc-tests area=<an area of documented.json> [module=<its path in the test names>]
//   // parity-page: measured-rules group="<the group's name on the page>"
//
// MODULES and DOC_TESTS below are the rows from before the markers, kept until the branches that still append to them have
// landed. Each run reads both: the lists' rows in their places, then the markers' other rows by file (`docTests`,
// `measuredModules`). A module in a list and in a marker must say the same in both, or the run stops.

// Measured rules: the module's name under render/ and its group. New rows go in a marker at the top of the test file, not here.
export const MODULES = [
	['tone_tests', 'Tone curve, fog and bloom'],
	['quality_tests', 'Graphics quality levels'],
	['texture_alpha_tests', 'Texture alpha'],
	['sun_shadow_tests', 'Sun shadows'],
	['surface_rule_tests', 'Surfaces'],
	['post_tests', 'Blur and sun rays'],
	['sky_image_tests', 'Stars and sky images'],
	['glass_tests', 'Glass'],
];

// Test modules whose expected values come from Roblox's documentation or a Studio recording through the public API:
// the module's path in the test names, its source file under crates/r-object/src, and the Documented area its tests go
// to when they quote no member that names one. New rows go in a marker at the top of the test file, not here.
export const DOC_TESTS = [
	['scene::documented_tests', 'scene/documented_tests.rs', 'vfx'],
	['render::documented_tests', 'render/documented_tests.rs', 'surfaces'],
	['scene::docs_light_tests', 'scene/docs_light_tests.rs', 'lighting'],
	['render::docs_light_tests', 'render/docs_light_tests.rs', 'lighting'],
	['render::docs_light_source_tests', 'render/docs_light_source_tests.rs', 'lights'],
	['render::docs_lighting_tests', 'render/docs_lighting_tests.rs', 'lighting'],
	['render::docs_post_tests', 'render/docs_post_tests.rs', 'post'],
	['render::docs_sky_tests', 'render/docs_sky_tests.rs', 'sky'],
	['scene::terrain::tests', 'scene/terrain/tests.rs', 'terrain'],
	['render::gaps_tests', 'render/gaps_tests.rs', 'world-gui'],
	['render::local_light_tests', 'render/local_light_tests.rs', 'lights'],
	['render::vfx_docs_tests', 'render/vfx_docs_tests.rs', 'vfx'],
	['render::particle_docs_tests', 'render/particle_docs_tests.rs', 'vfx'],
	['render::recorded_light_sources_tests', 'render/recorded_light_sources_tests.rs', 'lights'],
	['render::recorded_lighting_tests', 'render/recorded_lighting_tests.rs', 'lighting'],
	['render::recorded_post_tests', 'render/recorded_post_tests.rs', 'post'],
	['render::recorded_sky_tests', 'render/recorded_sky_tests.rs', 'sky'],
	['render::docs_material_tests', 'render/docs_material_tests.rs', 'materials'],
	['render::world_docs_tests', 'render/world_docs_tests.rs', 'adornments'],
	['render::camera_docs_tests', 'render/camera_docs_tests.rs', 'camera'],
	['render::terrain_docs_tests', 'render/terrain_docs_tests.rs', 'terrain'],
	['render::docs_parts_tests', 'render/docs_parts_tests.rs', 'parts'],
	['render::docs_meshes_tests', 'render/docs_meshes_tests.rs', 'meshes'],
	['render::docs_surfaces_tests', 'render/docs_surfaces_tests.rs', 'surfaces'],
	['render::recorded_materials_tests', 'render/recorded_materials_tests.rs', 'materials'],
	['render::recorded_truss_tests', 'render/recorded_truss_tests.rs', 'parts'],
	['render::recorded_camera_tests', 'render/recorded_camera_tests.rs', 'camera'],
	['render::recorded_meshes_tests', 'render/recorded_meshes_tests.rs', 'meshes'],
	['render::recorded_parts_tests', 'render/recorded_parts_tests.rs', 'parts'],
];

// The fields each kind of marker takes, and which of them it must give
const MARKED = { 'doc-tests': { fields: ['area', 'module'], needs: ['area'] }, 'measured-rules': { fields: ['group'], needs: ['group'] } };

// A source file's parity-page marker, `{ kind, fields }`, or null. `file` names it in errors. It must be in the comments at the top
// of the file, before any code, where no test's comments can take it in; one file has one at most.
export function marker(source, file) {
	let found = null, code = false;
	source.split(/\r?\n/).forEach((line, i) => {
		const m = /^\s*\/\/!?\s*parity-page\s*:(.*)$/.exec(line);
		if (!m) {
			if (!/^\s*(\/\/.*)?$/.test(line)) code = true;
			return;
		}
		const at = `${file}:${i + 1}`;
		if (code) throw new Error(`collect: ${at}: a parity-page marker goes in the comments at the top of its file, before any code`);
		if (found) throw new Error(`collect: ${at}: a second parity-page marker: a file has one`);
		const kind = /^\s*([a-z-]+)/.exec(m[1])?.[1];
		const spec = MARKED[kind];
		if (!spec) throw new Error(`collect: ${at}: "${m[1].trim()}" is no parity-page marker: it begins with ${Object.keys(MARKED).join(' or ')}`);
		const rest = m[1].slice(m[1].indexOf(kind) + kind.length).trim();
		const fields = {};
		for (const f of rest.matchAll(/([a-z]+)=(?:"([^"]*)"|([^\s"]+))|(\S+)/g)) {
			if (f[4] || !spec.fields.includes(f[1])) throw new Error(`collect: ${at}: ${kind} takes ${spec.fields.map((n) => `${n}=`).join(' and ')}, not "${f[0]}"`);
			if (f[1] in fields) throw new Error(`collect: ${at}: ${f[1]}= given twice`);
			fields[f[1]] = f[2] ?? f[3];
		}
		for (const name of spec.needs) if (!fields[name]) throw new Error(`collect: ${at}: ${kind} needs ${name}=`);
		found = { kind, fields };
	});
	return found;
}

// Every .rs file under `dir`, by its path from there with `/`, in order
function rustFiles(dir, under = '') {
	return readdirSync(join(dir, under), { withFileTypes: true })
		.flatMap((entry) => (entry.isDirectory() ? rustFiles(dir, `${under}${entry.name}/`) : entry.name.endsWith('.rs') ? [`${under}${entry.name}`] : []))
		.sort();
}

// The rows the markers of r-object's sources under `root` give: `docs` as DOC_TESTS's, `measured` as MODULES's, each by file. A
// documented module's path in the test names is its file's (render/docs_x_tests.rs: render::docs_x_tests) unless module= says
// otherwise; a measured one's file is in render/, as MODULES's are.
export function registered(root = ROOT) {
	const docs = [], measured = [];
	for (const file of rustFiles(join(root, SRC))) {
		const source = readFileSync(join(root, SRC, file), 'utf8');
		if (!source.includes('parity-page')) continue;
		const found = marker(source, `${SRC}/${file}`);
		if (!found) continue;
		if (found.kind === 'doc-tests') docs.push([found.fields.module ?? file.replace(/(\/mod)?\.rs$/, '').replaceAll('/', '::'), file, found.fields.area]);
		else if (/^render\/[^/]+\.rs$/.test(file)) measured.push([file.slice('render/'.length, -'.rs'.length), found.fields.group]);
		else throw new Error(`collect: ${SRC}/${file}: a measured-rules module is a file in ${SRC}/render/`);
	}
	return { docs, measured };
}

// One list of `listed`'s rows and `found`'s (the markers'): the listed rows as they are and in their places, so that a page from
// before the markers reads the same, then the others in `found`'s order. A module both give must have the same row in both, and
// no two rows may name one file (a row's second field, where it has one, for DOC_TESTS): else the run stops.
export function union(listed, found, what) {
	const show = (row) => JSON.stringify(row);
	const rows = [...listed];
	const byModule = new Map(listed.map((row) => [row[0], row]));
	for (const row of found) {
		const had = byModule.get(row[0]);
		if (had && show(had) !== show(row)) throw new Error(`collect: ${row[0]} is ${show(had)} in ${what} and ${show(row)} by its marker: make them say the same`);
		if (had) continue;
		byModule.set(row[0], row);
		rows.push(row);
	}
	if (what === 'DOC_TESTS') {
		const byFile = new Map();
		for (const [module, file] of rows) {
			if (byFile.has(file) && byFile.get(file) !== module) throw new Error(`collect: ${file} is both ${byFile.get(file)} and ${module}: one module a file`);
			byFile.set(file, module);
		}
	}
	return rows;
}

// The documented test modules, DOC_TESTS's and the markers', and the measured-rule ones, MODULES's and the markers'
export const docTests = (root = ROOT) => union(DOC_TESTS, registered(root).docs, 'DOC_TESTS');
export const measuredModules = (root = ROOT) => union(MODULES, registered(root).measured, 'MODULES');

// `ok`, `failed` or `ignored` per test name, from every log in `dir`
// (libtest's --logfile puts an #[ignore] reason or a should_panic message between the result and the name:
// `ignored: known failing: … render::x::y`, so a module whose tests are all ignored still shows it ran)
export function readLogs(dir) {
	const results = new Map();
	for (const file of readdirSync(dir).filter((name) => name.endsWith('.log') || name.endsWith('.txt'))) {
		for (const line of readFileSync(join(dir, file), 'utf8').split(/\r?\n/)) {
			const shard = /^(ok|failed|ignored)(?:: .*)? (\S+)$/.exec(line.trim());
			if (shard) results.set(shard[2], shard[1]);
			const plain = /^test (\S+) \.\.\. (ok|FAILED|ignored)\b/.exec(line.trim());
			if (plain) results.set(plain[1], plain[2] === 'FAILED' ? 'failed' : plain[2]);
		}
	}
	return results;
}

// The tests of a module's source: name, line, the doc comment above it and its #[ignore] reason, if any
export function sourceTests(source) {
	const lines = source.split('\n');
	const tests = [];
	for (let i = 0; i < lines.length; i++) {
		if (!/^\s*#\[test\]/.test(lines[i])) continue;
		let j = i + 1, ignore = null;
		const ignoreOf = (line) => {
			const m = /^\s*#\[ignore(?:\s*=\s*"((?:[^"\\]|\\.)*)")?\]/.exec(line);
			if (m) ignore = m[1] ?? 'ignored';
		};
		// (the attribute may stand before #[test] as well as after it)
		for (let k = i - 1; k >= 0 && /^\s*#\[/.test(lines[k]); k--) ignoreOf(lines[k]);
		for (; j < lines.length && /^\s*#\[/.test(lines[j]); j++) ignoreOf(lines[j]);
		const fn = /^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)/.exec(lines[j]);
		if (!fn) continue;
		const doc = [];
		for (let k = i - 1; k >= 0 && /^\s*(\/\/\/|#\[)/.test(lines[k]); k--) if (/^\s*\/\/\//.test(lines[k])) doc.unshift(lines[k].replace(/^\s*\/\/\/\s?/, ''));
		// (and the comments in its body, up to the next test or doc comment, where tests quote the docs too)
		for (let k = j + 1; k < lines.length && !/^\s*(#\[test\]|\/\/\/)/.test(lines[k]); k++) if (/^\s*\/\/(?!\/)/.test(lines[k])) doc.push(lines[k].replace(/^\s*\/\/\s?/, ''));
		let end = j + 1;
		while (end < lines.length && !/^\s*(#\[test\]|\/\/\/)/.test(lines[end])) end++;
		tests.push({ fn: fn[1], line: j + 1, end, doc: doc.join(' '), ignore, body: lines.slice(j, end).join('\n') });
	}
	return tests;
}

// The documented members a test's comments quote, as the keys of documented.json's cases (`Class.Member`,
// `Enum.Item`, `Class:Method()`). After a reference page's path ("reference/engine/classes/Sky: SunAngularSize and
// MoonAngularSize ..."), a bare word that is one of `known`'s members of that class counts as quoted too.
export function quoted(doc, known = new Set()) {
	const keys = new Set();
	const pages = [...doc.matchAll(/classes\/([A-Z]\w*)/g)];
	pages.forEach((page, n) => {
		const text = doc.slice(page.index + page[0].length, pages[n + 1]?.index ?? doc.length);
		for (const word of text.matchAll(/\b([A-Z]\w*)\b/g)) {
			if (known.has(`${page[1]}.${word[1]}`)) keys.add(`${page[1]}.${word[1]}`);
			if (known.has(`${page[1]}:${word[1]}()`)) keys.add(`${page[1]}:${word[1]}()`);
		}
	});
	for (const m of doc.matchAll(/\bEnum\.([A-Z]\w*)\.([A-Z]\w*)/g)) keys.add(`${m[1]}.${m[2]}`);
	for (const m of doc.matchAll(/\b([A-Z][A-Za-z0-9]*)([.:])([A-Z][A-Za-z0-9_]*)(\(\))?/g)) {
		if (m[1] === 'Enum') continue;
		keys.add(m[2] === ':' || m[4] ? `${m[1]}:${m[3]}()` : `${m[1]}.${m[3]}`);
	}
	// (a Terrain's materials are cases of their own, beside Enum.Material's)
	for (const m of doc.matchAll(/\bTerrain material ([A-Z]\w*)/g)) keys.add(`Terrain material ${m[1]}`);
	return keys;
}

// A documented case's key: its name up to a parenthesised remark ("Material.Neon (2022 materials)": "Material.Neon"; a
// method's own "()" stays)
const keyOf = (name) => name.replace(/\s+\(.*\)$/, '');
// A documented rule (a sentence the docs state) is its own key: only a test that quotes it covers it
const caseKey = (c) => (c.quote ? c.name : keyOf(c.name));
// What tells apart the cases of one enum item: the property it is the value of ("NormalId.Right (SpotLight.Face)":
// "SpotLight.Face") or another remark ("Material.Brick (pre-2022 materials)"). An item with several cases is covered for
// the properties a test names alone, and for another remark by a test that writes the case's whole name.
const takenBy = (c) => (c.quote ? null : /\s\((.*)\)$/.exec(c.name)?.[1] ?? null);

// What covers what among the areas' cases: `covers(keys, doc)`, the cases' names a test whose comments `doc` quote `keys`
// stands in for with the area of the first, and `isCovered(case, covered)`
export function coverage(areas) {
	const areaOfKey = new Map(), takers = new Map();
	for (const area of areas) for (const c of area.cases) {
		const key = caseKey(c);
		if (!areaOfKey.has(key)) areaOfKey.set(key, area.id);
		if (takenBy(c)) takers.set(key, [...(takers.get(key) ?? []), { name: c.name, property: takenBy(c), area: area.id }]);
	}
	const shared = (key) => (takers.get(key)?.length ?? 0) > 1;
	return {
		known: areaOfKey,
		covers(keys, doc = '') {
			const named = new Set(keys);
			const found = keys.filter((key) => areaOfKey.has(key)).flatMap((key) => (shared(key) ? takers.get(key).filter((taker) => named.has(taker.property) || doc.includes(taker.name)) : [{ name: key, area: areaOfKey.get(key) }]));
			return { names: found.map((c) => c.name), area: found[0]?.area ?? null };
		},
		isCovered: (c, covered) => covered.has(takenBy(c) && shared(caseKey(c)) ? c.name : caseKey(c)),
	};
}

// How many words of a documented rule a test must quote, in order, to cover it
const QUOTED_WORDS = 6;

// Whether a test's comments, as lowercase words, quote `quote` (a rule's lowercase words): QUOTED_WORDS of them in a row,
// or all of a shorter one
export function quotes(text, quote) {
	let rule = quoteRuns.get(quote);
	if (!rule) {
		const w = quote.split(' ');
		const n = Math.min(QUOTED_WORDS, w.length);
		quoteRuns.set(quote, rule = { n, runs: wordRuns(w, n) });
	}
	if (text !== asked.text) asked = { text, runs: new Map() };
	let has = asked.runs.get(rule.n);
	// (the words with a space on both sides)
	if (!has) asked.runs.set(rule.n, has = new Set(wordRuns(text.split(' ').slice(1, -1), rule.n)));
	return rule.runs.some((run) => has.has(run));
}
// Every `n` words in a row of `words`. A page asks about every rule for one test after another, so quotes keeps the runs of
// the rules and of the last text: searching each text for each run was 104 of the 128 s of tools/board/test.mjs
const wordRuns = (words, n) => Array.from({ length: Math.max(0, words.length - n + 1) }, (_, i) => words.slice(i, i + n).join(' '));
const quoteRuns = new Map();
let asked = { text: null, runs: null };
// Marks the rules whose words another member's page has too ("Reflections on smooth surfaces are sharp and concentrated", of a
// MaterialVariant's, a TerrainDetail's and a SurfaceAppearance's RoughnessMap): quoting one does not tell whose it is
export function markShared(rules) {
	const runs = (quote) => wordRuns(quote.split(' '), Math.min(QUOTED_WORDS, quote.split(' ').length));
	const members = new Map();
	for (const { member, quote } of rules) if (member) for (const run of runs(quote)) members.set(run, (members.get(run) ?? new Set()).add(member));
	for (const rule of rules) rule.shared = Boolean(rule.member) && runs(rule.quote).some((run) => members.get(run).size > 1);
	return rules;
}
// Whether a test covers a documented rule: it quotes the sentence and, for a shared one, names the rule's member
export function coversRule(keys, text, rule) {
	return quotes(text, rule.quote) && (!rule.shared || keys.includes(rule.member));
}
const lowerWords = (text) => ` ${(text.toLowerCase().match(/[a-z0-9]+/g) ?? []).join(' ')} `;

// Recordings r-object's own constants were fitted on, or chosen between fits by (named beside those constants): agreeing with
// them proves nothing, so no case may be decided by one. A fit adds its recordings here.
export const FITTED_ON = [
	'3d-light/local-lights/2026-12-16-175822-88b69e',
	'3d-light/point-light-variants/2026-12-16-175910-be90ef',
	'3d-light/point-light-specular/2026-12-16-180601-fb9e67',
	'3d-light/point-light-peak/2026-12-16-175858-ddb074',
	'3d-surface/materials/2026-12-16-175834-8fec45',
	'3d-surface/neon-ladder/2026-12-17-023450-0262b3',
	'3d-surface/decal-shine-realistic-mirror/2026-12-19-190000-ee702e',
	'3d-surface/decal-shine-realistic-off/2026-12-19-192332-515462',
	'3d-surface/decal-shine-soft-mirror/2026-12-19-184041-1941bf',
	'3d-surface/decal-shine-soft-off/2026-12-19-184811-b8a251',
	'3d-surface/decal-shine-2022-mirror/2026-12-19-202413-35056e',
	'3d-surface/decal-shine-2022-off/2026-12-19-203402-cc22fa',
	'3d-surface/decal-shine-late-2022-mirror/2026-12-19-213901-1c9e13',
	'3d-surface/decal-shine-late-2022-off/2026-12-19-220738-559145',
	'3d-surface/audit-mesh-csg-uvs/2026-12-20-124331-21e256',
	// (every take of these two families: LightingStyle Soft's occlusion was fitted on the greys, and what it acts on was found on the block and floor)
	'3d-surface/ao-greys-',
	'3d-surface/ao-foot-',
];

// The queued scene's case a test decides: its comments say `Decides "<case>"` and name the recording the expected value was
// read from (`3d-light/audit-lighting-ambient-0-0-0/2026-12-16-175822-88b69e`). One case a test, so that each stays a case
// of its own whether it matches or not; null when a test decides none.
export function decides(doc, probes) {
	const named = [...doc.matchAll(/\bDecides "([^"]+)"/g)].map((m) => m[1]);
	if (named.length === 0) return null;
	if (named.length > 1) throw new Error(`collect: one test decides ${named.length} cases (${named.join('; ')}): write one test for each`);
	const fitted = FITTED_ON.find((recording) => doc.includes(recording));
	if (fitted) throw new Error(`collect: a test decides "${named[0]}" by ${fitted}, which r-object's constants were fitted on`);
	const probe = probes.find((p) => p.cases.includes(named[0]));
	if (!probe) throw new Error(`collect: a test decides "${named[0]}", which no scene of probes.json has`);
	const recording = /\b([\w-]+\/[\w-]+)\/\d{4}-\d\d-\d\d-\d{6}-[0-9a-f]{6}\b/.exec(doc)?.[1];
	const scene = probe.probe.endsWith('*') ? recording?.startsWith(probe.probe.slice(0, -1)) : recording === probe.probe;
	if (!scene) throw new Error(`collect: the test that decides "${named[0]}" must name a recording of ${probe.probe}${recording ? `, not of ${recording}` : ''}`);
	return named[0];
}

// The cases of probes.json that a scene of the scene board decides (a probe's `board`: { "<case>": "<group>/<name>" }): scenes that show
// just what the case names, recorded and scored there, so they are not recorded again. `scenes`: boardCategory's result. Returns the
// case's entry in the page's form, with `ok`, or with a `reason` where the board has not measured the scene. A scene whose texture Roblox
// places anew each time (tools/board/README.md "Textures that move") decides a material by the texture's own check, not by the floor round it.
// Null where the board has no such scene (a test's own small board): the case then has no recording. collect.test.mjs holds that the scene
// board itself has every scene named here.
export function decidedByBoard(name, scene, board, scenes) {
	const at = scene.indexOf('/'), id = scene.slice(0, at), title = board.groups.find((g) => g.id === id)?.title;
	const group = scenes.category.groups[board.groups.filter((g) => board.cases.some((c) => c.group === g.id)).findIndex((g) => g.id === id)];
	const entry = group && [...group.failing, ...group.passing, ...(group.notMeasured ?? [])].find((c) => c.name === scene.slice(at + 1));
	if (!entry) return null;
	if (entry.reason) return { ...entry, name };
	const client = board.cases.find((c) => c.group === id && c.name === entry.name).client;
	const by = (board.otherClients ?? []).find((o) => o.id === client)?.source ?? board.client.source;
	const { lines, differ } = scenes.results[title][entry.name];
	const texture = lines.findIndex((line) => line.startsWith("On its textured parts, the material's texture"));
	if (texture >= 0) {
		const off = differ.find(([line]) => line === texture);
		return { by, name, path: entry.path, ok: !off, ...(off?.[1] ? { note: `${off[1]}.` } : {}) };
	}
	return { by, name, path: entry.path, ok: differ.length === 0, ...(differ.length ? { match: lines.length - differ.length, total: lines.length } : {}) };
}

// What r-object draws with art of its own where no Roblox install is read, as these tests' renderers never do (render/own_art.rs):
// the members of these classes and these enum items. A test that quotes one holds the documented statement (a stud is square, a
// colour tints a flame) on r-object's own art; Roblox's art for it is not compared there. A Studio recording of the same thing is
// a case of its own, and it alone decides the picture.
export const OWN_ART = {
	classes: ['Fire', 'Smoke', 'Sparkles', 'Explosion', 'Shirt', 'Pants', 'ShirtGraphic', 'CharacterMesh'],
	keys: ['SurfaceType.Studs', 'SurfaceType.Inlet', 'SurfaceType.Weld', 'SurfaceType.Glue', 'SurfaceType.Universal', 'MeshType.Head', 'MaterialPattern.Organic', 'ImageHandleAdornment.Image', 'ImageHandleAdornment.ImageContent'],
};
export const drawsOwnArt = (keys) => keys.some((key) => OWN_ART.keys.includes(key) || OWN_ART.classes.includes(key.split(/[.:]/)[0]));

// What the page says of the matching tests that draw r-object's own art: how many (`own`). Null without any.
export function ownArtNote(own) {
	if (!own) return null;
	return `In ${own.toLocaleString('en-US')} of the matching cases r-object draws a picture of its own where Roblox has one: studs and other surface marks, fire, smoke, sparkles, explosions, classic clothing and character meshes. Those cases check the documented rule, not how Roblox's own picture looks.`;
}

// Whether a test compares with a Studio recording, by its comment and its module's header, and whether our own automation tool made it
const NAMES_RECORDING = /\b\d{4}-\d\d-\d\d-\d{6}-[0-9a-f]{6}\b|\bstudio-(?:harness|automation)\b/;
export function recordedBy(doc, header) {
	const automated = /\bstudio-automation\b/, plain = /\bstudio-harness\b/;
	if (!NAMES_RECORDING.test(doc)) return null;
	if (automated.test(doc) || /\bautomation\/\S+\/\d{4}-/.test(doc)) return 'automation';
	return automated.test(header) && !plain.test(header) ? 'automation' : 'studio';
}

// What a test whose scene is lit by Roblox's default sky says in its comment
export const NEEDS_SKY = "Needs Roblox's default sky from an install.";

// Whether a test needs a Roblox install: it reads a scene made with `Shot::installed` (render/recorded_scenes.rs), which compares
// nothing without one, and its comment says so. A scene of many pictures (`Drawn`, render/recorded_cells.rs) is as the function that
// makes its shots. A test whose comment and scene disagree is refused: one that skipped its comparison unannounced would count as a
// match. Every comparison of a scene has a name that begins with `shows` or `judged`.
export function needsInstall(test, source) {
	const kinds = new Map([...source.matchAll(/\bstatic\s+(\w+)\s*:\s*Shot\s*=\s*Shot::(new|installed)(?:_through_its_camera|_at)?\(/g)].map((m) => [m[1], m[2]]));
	const makers = new Map([...source.matchAll(/\bconst fn (\w+)\([^)]*\)\s*->\s*Shot\s*\{\s*Shot::(new|installed)(?:_through_its_camera|_at)?\(/g)].map((m) => [m[1], m[2]]));
	for (const [, name, maker] of source.matchAll(/\bstatic\s+(\w+)\s*:\s*Drawn\s*=\s*Drawn::new\(\s*draws!\(\s*(\w+)\s*\)/g)) if (makers.has(maker)) kinds.set(name, makers.get(maker));
	const read = [...test.body.matchAll(/\b([A-Z][A-Z0-9_]*)\s*\.\s*(?:shows|judged)\w*\(|\bshows_faces\(\s*&\s*([A-Z][A-Z0-9_]*)/g)].map((m) => m[1] ?? m[2]);
	const unknown = read.filter((name) => !kinds.has(name));
	if (unknown.length) throw new Error(`collect: ${test.fn} reads ${unknown.join(', ')}, which its file makes with neither Shot::new nor Shot::installed`);
	const installed = read.some((name) => kinds.get(name) === 'installed');
	const says = test.doc.includes(NEEDS_SKY);
	if (installed && !says) throw new Error(`collect: ${test.fn} reads a scene made with Shot::installed, and its comment does not say "${NEEDS_SKY}"`);
	if (says && !installed) throw new Error(`collect: ${test.fn} says "${NEEDS_SKY}" and reads no scene made with Shot::installed`);
	return installed;
}

// Whether a test only holds a known difference where it is (`shows_but_one`, render/recorded_scenes.rs: every point matches but one, which
// may get no worse). It passes with that point off, so it is no case: the test ignored as known to differ is, and shows as open. Refused
// where no such test of its file names it, as the point would then be off without the page saying so.
export function holdsOpenPoint(test, tests) {
	if (!/\.\s*shows_but_one\(/.test(test.body)) return false;
	if (!tests.some((t) => /^known failing:/.test(t.ignore ?? '') && new RegExp(`\\b${test.fn}\\b`).test(t.ignore))) throw new Error(`collect: ${test.fn} holds a point that is known to differ, and no test ignored as "known failing: ..." names it`);
	return true;
}

// The comparisons a run on a PC with an install made (--scored: the lines render/recorded_scenes.rs writes, `<file>\t<line>\t
// pass|fail\t<largest difference>`), each where its test asked for it
export function readScored(dir) {
	const scored = [];
	for (const file of readdirSync(dir).filter((name) => /^scored-.*\.tsv$/.test(name))) {
		for (const line of readFileSync(join(dir, file), 'utf8').split(/\r?\n/).filter(Boolean)) {
			const [path, at, result, worst] = line.split('\t');
			if (!['pass', 'fail'].includes(result) || !Number.isFinite(Number(at)) || !Number.isFinite(Number(worst))) throw new Error(`collect: ${file}: not a comparison: ${line}`);
			// A test crate reaches its source through crates/r-object-tests-*/../r-object/src.
			scored.push({ path: posix.normalize(path.replaceAll('\\', '/')), line: Number(at), pass: result === 'pass', worst: Number(worst) });
		}
	}
	return scored;
}

// How a test that needs an install goes on the page: as the PC's run found it where `scored` has its comparisons, else not run
// (which the record of an earlier run may answer: withInstalled). A test that fails keeps its failure.
export function installCase(named, test, result, scored) {
	const made = (scored ?? []).filter((c) => c.path.endsWith(named.path) && c.line >= test.line && c.line <= test.end);
	const numbers = made.length ? { largest_difference: Math.max(...made.map((c) => c.worst)) } : undefined;
	if (result === 'failed' || made.some((c) => !c.pass)) return { ...named, ok: false, needs: NEEDS, ...(numbers ? { note: `Some of its pixels are up to ${numbers.largest_difference} of 255 from Roblox's.`, numbers } : {}) };
	if (result !== 'ok') return { ...named, ok: false, needs: NEEDS, note: 'The test gave no result.' };
	if (made.length) return { ...named, ok: true, needs: NEEDS, numbers };
	return { ...named, ok: false, needs: NEEDS, not_run: true, note: reasonText('notMeasured', 'needs-roblox') };
}

// Why a test isn't measured, which its source says with a reason of states.mjs's list, by its key:
//
//   /// Not measured (<reason>)[: one sentence that explains it to a reader of the page].
//   #[ignore = "not measured (<reason>)[: ...]"]
//
// (The test may still run, as a guard against regressions.) The rows here are the texts from before the keys, each with its reason and,
// where it helps a reader, an explanation. Don't add rows: write the key in the test. Any other text stops the run.
const FRAME_TIMES = "It doesn't say how long each frame took.";
const OLDER_MARKERS = [
	[/^undecided: Studio's own takes differ/, 'recordings-disagree'],
	[/^undecided: can't be told from /, 'recording-unclear', "They don't tell this material from a plain one."],
	[/^pending Studio recording /, 'no-recording'],
	[/^Not measured: .*\black(s)? measured (client )?frame times\b/, 'recording-incomplete', FRAME_TIMES],
	[/^Not measured: (its views?|its card|the slabs)\b.* not recorded yet\b/, 'no-recording'],
	[/^Not measured: no allowed source makes a texture whose mip levels we choose\b/, 'not-recordable', "A script can't give a texture chosen smaller versions of itself."],
	[/^Not measured: it needs a sky of one colour\b/, 'not-recordable', "A script can't give Roblox a sky of a single colour."],
	[/^Not measured: a SpecialMesh can't be given an image of ours\b/, 'not-recordable', "A script can't give a SpecialMesh a picture of its own."],
	[/^Not measured: .*\bvertex alpha has no allowed stand-in\b/, 'not-recordable', "A script can't give a mesh with see-through corners a shadow."],
	[/^Not measured: the client's opaque Glass floor\b/, 'recordings-disagree'],
	[/^Not measured: .*\bsaved variant maps were (un)?verified\b/, 'textures-unconfirmed'],
	[/^Not measured: the white slabs\b.*\bstill need matching views\b/, 'no-recording'],
];

// The reason and explanation of a text that says a test isn't measured (`#[ignore]`'s, or a comment's from its "Not measured" on), or null
export function markerReason(text, where) {
	if (/^not measured\s*\(/i.test(text)) {
		// (the explanation is one sentence: a comment goes on with other things)
		const [, state, colon, rest] = /^(not measured\s*\([^)]*\))\s*(:\s*)?(.*)$/is.exec(text) ?? [null, text, '', ''];
		return parseNotMeasured(colon ? `${state}: ${/^.*?[.!?](?=\s|$)/s.exec(rest)?.[0] ?? rest}` : state, where);
	}
	const row = OLDER_MARKERS.find(([shape]) => shape.test(text));
	if (row) return { reason: row[1], ...(row[2] ? { note: row[2] } : {}) };
	if (/^(not measured|undecided|pending)\b/i.test(text)) throw new Error(`collect: ${where}: "${text.slice(0, 80)}" must read "not measured (<reason>)", with a reason from ${HERE}/states.mjs`);
	return null;
}

// Why a test of a module's source isn't measured, by its comment or its #[ignore], or null
function unmeasured(test, path) {
	const at = /\bNot measured(?=\s*[:(])/.exec(test.doc)?.index;
	return (at === undefined ? null : markerReason(test.doc.slice(at), `${path}:${test.line}`)) ?? (test.ignore ? markerReason(test.ignore, `${path}:${test.line}`) : null);
}

// What the page says of a test ignored because it is known to differ ("known failing: ..."). The text in the source is for whoever fixes
// it. The page draws "3 of its 6 points differ" as the share that match, and says the rest in a sentence where one of these shapes has it.
const DIFFER_SHAPES = [
	[/^its (\w+)'s mean is [\d.]+ too (low|high)/, (m) => `Its ${m[1]} is too ${m[2] === 'low' ? 'dark' : 'bright'} on average.`],
	[/^its (\w+)'s (?:steps|contrast)\b/, (m) => `The pattern on its ${m[1]} is different.`],
	[/^docs vs older measurement\b/, () => 'r-object follows an older measurement here, and the documentation says otherwise.'],
	[/^Studio draws \w+ without the 2022 materials otherwise than with them\b/, () => 'Roblox has an older version of this material for places without the 2022 materials. r-object draws the 2022 one in both.'],
	[/^r-object draws the clouds of every moment in one place/, () => 'The clouds stand still in r-object.'],
];
export function knownToDiffer(ignore) {
	const text = ignore.replace(/^known failing:\s*/, '');
	const points = /^(\d+) of (?:its )?(\d+)(?: points?)? differs?\b/.exec(text);
	if (points && Number(points[1]) > 0 && Number(points[1]) <= Number(points[2])) return { match: Number(points[2]) - Number(points[1]), total: Number(points[2]), unit: 'points' };
	for (const [shape, say] of DIFFER_SHAPES) {
		const m = shape.exec(text);
		if (m) return { note: say(m) };
	}
	return {};
}

// What the page says of the blocks whose texture Studio places differently each time a part is built (render/recorded_faces.rs):
// `tests`, the documented tests with their comments. Null without any.
export function facesNote(tests) {
	const judged = tests.filter((t) => /\bJudged by its faces\b/.test(t.doc));
	if (judged.length === 0) return null;
	const away = judged.filter((t) => t.away).length;
	return `Roblox places many textures differently each time a part is built, so no two recordings of such a block look alike. For ${judged.length} recorded blocks we compare the average colour, the contrast and the size of the pattern on each face instead of single pixels. ${away ? `Roblox's own recordings settle ${judged.length - away} of them that way; the other ${away} are not measured.` : "Roblox's own recordings settle all of them that way."}`;
}

// The members and sentences of the docs that don't apply to r-object (not-rendered.json), each with a reason of states.mjs's list by its
// key and, where it helps a reader, a sentence that explains it (`note`). They are the only cases outside the total. `input`: what
// decides only who gets input, such as whether a GUI's buttons take clicks; `script-value`: a value scripts read that changes nothing
// drawn, such as BillboardGui.CurrentDistance; `interface`: what r-interface's drawing of a GUI decides alone, such as a GuiObject wholly
// outside a BillboardGui's canvas not being drawn (r-object's tests draw GUIs with a stand-in, render/plain_frames.rs, so a test of it here
// would test the stand-in). A member may be of the first two (SurfaceGuiBase.Active changes nothing in a picture), and of no other.
export const NOT_RENDERED = Object.keys(NOT_APPLICABLE).filter((key) => NOT_APPLICABLE[key].engine === 'r-object');
const MEMBER_REASONS = ['input', 'script-value'];

// The cases of not-rendered.json by name, each named as documented.json names it, with one of NOT_RENDERED's reasons
export function notRendered(list, areas) {
	const sentences = new Set(areas.flatMap((a) => a.cases.filter((c) => c.quote).map((c) => c.name)));
	const members = new Set(areas.flatMap((a) => a.cases.filter((c) => !c.quote).map((c) => c.name)));
	const byName = new Map();
	for (const c of list.cases) {
		if (!sentences.has(c.name) && !(MEMBER_REASONS.includes(c.reason) && members.has(c.name))) throw new Error(`collect: not-rendered.json names "${c.name}", which is no sentence of documented.json${members.has(c.name) ? ` (a member's reason may be only ${MEMBER_REASONS.join(' or ')})` : ''}`);
		if (!NOT_RENDERED.includes(c.reason)) throw new Error(`collect: not-rendered.json: "${c.name}" has the reason "${c.reason}", not one of ${NOT_RENDERED.join(', ')}`);
		if (c.note !== undefined && !/^(?:[A-Z]|r-(?:object|interface|engine)\b).*\.$/s.test(c.note)) throw new Error(`collect: not-rendered.json: the note of "${c.name}" is no sentence`);
		if (byName.has(c.name)) throw new Error(`collect: not-rendered.json names "${c.name}" twice`);
		byName.set(c.name, c);
	}
	return byName;
}

// What a category says of its cases that need a Roblox install, however our own PC found them
function onPcNote(groups) {
	const onPc = groups.flatMap((g) => [...g.failing, ...g.passing, ...(g.notMeasured ?? [])]).filter((c) => c.installed || c.reason === 'needs-roblox').length;
	if (!onPc) return [];
	const [cases, those] = onPc === 1 ? ['1 case is', 'it'] : [`${onPc.toLocaleString('en-US')} cases are`, 'those'];
	return [`${cases} lit by Roblox's default sky, which r-object reads from an installed Roblox. We check ${those} on our own PC, which has Roblox Studio.`];
}

// check-installed runs only the modules that need an install and records their raw regression results.
// The page decides which of those results count towards parity.
export function documentedCategory(results, documented, probes, apart = { cases: [] }, { scored = null, installed = null, installRun = false, partial = installRun, root = ROOT, tests = docTests(root), board = null, scenes = null } = {}) {
	const shownByNone = notRendered(apart, documented.areas);
	const areas = new Map(documented.areas.map((a) => [a.id, { ...a, tests: [], notMeasured: [] }]));
	const { known, covers, isCovered } = coverage(documented.areas);
	const covered = new Set();
	const decided = new Set();
	const rules = markShared(documented.areas.flatMap((a) => a.cases.filter((c) => c.quote).map((c) => ({ key: caseKey(c), quote: c.quote, area: a.id, member: /^[A-Z]\w*[.:]\w+(?:\(\))?(?=: )/.exec(c.name)?.[0] }))));
	let own = 0, recorded = 0, automation = 0, onBoard = 0;
	const all = [];
	for (const [module, file, fallback] of tests) {
		const path = `${SRC}/${file}`;
		if (!areas.has(fallback)) throw new Error(`collect: ${module} goes to area ${fallback}, which documented.json does not have`);
		const prefix = `${module}::`;
		const ran = [...results].filter(([test]) => test.startsWith(prefix));
		if (ran.length === 0 && partial) continue;
		if (ran.length === 0) throw new Error(`collect: no results for ${prefix}*: did every library test job write its log?`);
		const source = readFileSync(join(root, path), 'utf8');
		const header = source.split('\n').filter((line) => line.startsWith('//!')).join(' ');
		const found = sourceTests(source);
		for (const t of found) {
			if (holdsOpenPoint(t, found) && !installRun) continue;
			const text = lowerWords(t.doc);
			const settled = decides(t.doc, probes.probes);
			if (settled) decided.add(settled);
			const keys = [...quoted(t.doc, known)];
			const stands = covers(keys, t.doc);
			for (const rule of rules) if (!covered.has(rule.key) && coversRule(keys, text, rule)) covered.add(rule.key);
			for (const name of stands.names) covered.add(name);
			const area = areas.get(stands.area ?? fallback);
			const result = results.get(`${prefix}${t.fn}`);
			const named = { name: t.fn.replaceAll('_', ' '), path, line: t.line };
			const needs = needsInstall(t, source);
			const why = installRun && needs ? null : unmeasured(t, path);
			if (!why && !t.ignore && !needs && result === 'ok' && drawsOwnArt(keys)) own++;
			all.push({ doc: t.doc, away: Boolean(why) });
			const by = why ? null : recordedBy(t.doc, header);
			if (by) recorded++;
			if (by === 'automation') automation++;
			if (why) area.notMeasured.push(notMeasured(named, why.reason, why.note));
			else if (t.ignore) area.tests.push({ ...named, ok: false, ...knownToDiffer(t.ignore) });
			else if (needs) area.tests.push(installCase(named, t, result, scored));
			else if (result === 'ok') area.tests.push({ ...named, ok: true });
			else area.tests.push({ ...named, ok: false, ...(result === 'failed' ? {} : { note: 'The test gave no result.' }) });
		}
	}
	for (const p of probes.probes) {
		const area = areas.get(p.page);
		if (!area) throw new Error(`collect: probe ${p.probe} goes to area ${p.page}, which documented.json does not have`);
		for (const [c, scene] of Object.entries(p.board ?? {})) {
			if (!p.cases.includes(c)) throw new Error(`collect: probe ${p.probe} gives "${c}" a scene of the board and does not have that case`);
			if (decided.has(c)) throw new Error(`collect: "${c}" is decided by a test and by the scene ${scene}: keep one`);
			if (!scenes) continue;
			const result = decidedByBoard(c, scene, board, scenes);
			if (!result) continue;
			const { by, ...found } = result;
			decided.add(c);
			if (found.reason) area.notMeasured.push(found);
			else {
				area.tests.push(found);
				recorded++;
				onBoard++;
				if (by === 'studio-automation') automation++;
			}
		}
		for (const c of p.cases) if (!decided.has(c)) area.notMeasured.push(notMeasured({ name: `${c} (Studio)`, path: `${HERE}/probes.json` }, 'no-recording'));
	}
	let members = 0;
	const groups = [...areas.values()].map((area) => {
		const left = area.cases.filter((c) => !isCovered(c, covered));
		// (one a test covers after all is scored by that test)
		const outside = left.filter((c) => shownByNone.has(c.name)).map((c) => {
			const { reason, note } = shownByNone.get(c.name);
			return notApplicable({ name: c.name, path: `${HERE}/not-rendered.json`, url: c.url }, reason, note);
		});
		members += area.cases.length - outside.length;
		const away = [...area.notMeasured, ...left.filter((c) => !shownByNone.has(c.name)).map((c) => notMeasured({ name: c.name, path: `${HERE}/documented.json`, url: c.url }, 'no-test'))];
		const failing = area.tests.filter((t) => !t.ok).map(({ ok, ...t }) => t);
		const passing = area.tests.filter((t) => t.ok).map(({ ok, ...t }) => t);
		const names = new Set();
		for (const c of [...failing, ...passing, ...away, ...outside]) {
			if (names.has(c.name)) throw new Error(`collect: two cases named "${c.name}" in ${area.name}`);
			names.add(c.name);
		}
		// (a case CI could not run counts as our own PC found it; with no current record of that run it isn't measured)
		return withInstalled({ name: area.name, total: failing.length + passing.length + away.length, match: passing.length, failing, passing, ...(away.length ? { notMeasured: away } : {}), ...(outside.length ? { notApplicable: outside } : {}) }, groupId(area.id), installed);
	});
	const src = documented.source;
	const faces = facesNote(all);
	const ownArt = ownArtNote(own);
	return {
		id: 'documented',
		name: 'Documented behaviour',
		match: "What Roblox's documentation says about 3D objects that r-object draws that way.",
		roblox: `Roblox's documentation and Roblox Studio ${/^\d+\.\d+/.exec(src.studio)?.[0] ?? src.studio}`,
		how: [
			`Roblox's documentation has ${members.toLocaleString('en-US')} properties, enum items, methods and rules that say how the 3D objects r-object draws look.`,
			"Each test quotes the ones it checks and is a case in their place. It compares r-object's picture with what the documentation says, or with a Roblox Studio recording of the same scene, and matches when the picture agrees.",
			...(onBoard ? [`${onBoard.toLocaleString('en-US')} cases have no test of their own: a scene in the Scenes part shows just what they name, and its result is theirs.`] : []),
			...(automation ? [automationNote(automation, recorded, 'cases that compare with a recording')] : []),
			...(faces ? [faces] : []),
			...(ownArt ? [ownArt] : []),
			...onPcNote(groups),
		],
		groups,
	};
}

// A measured-rule module's group. Its tests count only when its header names a Studio recording through the public API
// (studio-public-api, or studio-harness) or our own automation tool's (studio-automation); in a module without one no test is
// measured, so a missing recording can never raise the row's share. In a recorded module a test ignored as known to differ differs, and one whose comment
// says "Not measured (<reason>)" (Roblox behaviour no accepted source can show today, say) isn't measured, in the total all the same: it
// still runs as a regression guard. One whose scene needs a Roblox install (`needsInstall`) counts as our own PC found it, like a
// documented case. Checks of r-object's own internals are no parity case and live in other modules (render/internal_tests.rs).
export function measuredGroup(module, name, path, source, results, { scored = null, installed = null, installRun = false } = {}) {
	const header = source.split('\n').filter((line) => line.startsWith('//!')).join(' ');
	const recorded = /studio-public-api|studio-harness|studio-automation/.test(header);
	if (!recorded && !/Roblox (\d+\.\d+) client|a Roblox client/.test(header)) throw new Error(`collect: ${path} does not say at its top what it is measured against (studio-public-api <capture file>, say)`);
	const prefix = `render::${module}::`;
	const parsed = sourceTests(source);
	const ignored = new Map(parsed.filter((t) => t.ignore).map((t) => [t.fn, t.ignore]));
	const needing = new Map(recorded ? parsed.filter((t) => needsInstall(t, source)).map((t) => [t.fn, t]) : []);
	const why = new Map(parsed.map((t) => [t.fn, installRun && needing.has(t.fn) ? null : unmeasured(t, path)]).filter(([, reason]) => reason));
	const held = new Set(parsed.filter((t) => holdsOpenPoint(t, parsed) && !installRun).map((t) => t.fn)); // (our own PC's run records both)
	const fnOf = (test) => test.slice(prefix.length);
	const tests = [...results].filter(([test, result]) => test.startsWith(prefix) && !held.has(fnOf(test)) && (result !== 'ignored' || ignored.has(fnOf(test))));
	if (tests.length === 0) throw new Error(`collect: no results for ${prefix}*: did every library test job write its log?`);
	const named = ([test]) => {
		const fn = fnOf(test);
		const line = source.split('\n').findIndex((text) => new RegExp(`\\bfn ${fn}\\(`).test(text));
		return { name: fn.replaceAll('_', ' '), path, ...(line >= 0 ? { line: line + 1 } : {}) };
	};
	const away = tests.filter((t) => !recorded || why.has(fnOf(t[0])));
	const rest = tests.filter((t) => !away.includes(t));
	const cases = rest.map((t) => {
		const [fn, result] = [fnOf(t[0]), t[1]];
		if (result === 'ignored') return { ...named(t), ok: false, ...knownToDiffer(ignored.get(fn)) };
		return needing.has(fn) ? installCase(named(t), needing.get(fn), result, scored) : { ...named(t), ok: result === 'ok' };
	});
	const failing = cases.filter((c) => !c.ok).map(({ ok, ...c }) => c);
	const passing = cases.filter((c) => c.ok).map(({ ok, ...c }) => c);
	const reasons = away.map((t) => (recorded ? notMeasured(named(t), why.get(fnOf(t[0])).reason, why.get(fnOf(t[0])).note) : notMeasured(named(t), 'old-source')));
	const group = withInstalled({ name, total: tests.length, match: passing.length, failing, passing, ...(reasons.length ? { notMeasured: reasons } : {}) }, ruleGroupId(module), installed);
	return { automated: recorded && /studio-automation/.test(header), group };
}

export function collect(results, { repo, commit, measured = new Date().toISOString(), board = null, scored = null, installed = null, root = ROOT, modules = measuredModules(root), tests = docTests(root) }) {
	const version = /^version\s*=\s*"([^"]+)"/m.exec(readFileSync(join(root, 'Cargo.toml'), 'utf8'))?.[1] ?? null;
	const groups = [];
	let automated = 0;
	for (const [module, name] of modules) {
		const path = `${SRC}/render/${module}.rs`;
		const group = measuredGroup(module, name, path, readFileSync(join(root, path), 'utf8'), results, { scored, installed });
		if (group.automated) automated += group.group.failing.length + group.group.match;
		groups.push(group.group);
	}
	const documented = JSON.parse(readFileSync(join(root, HERE, 'documented.json'), 'utf8'));
	const probes = JSON.parse(readFileSync(join(root, HERE, 'probes.json'), 'utf8'));
	const apart = JSON.parse(readFileSync(join(root, HERE, 'not-rendered.json'), 'utf8'));
	const scenes = board ? boardCategory(board) : null;
	const data = {
		schema: SCHEMA,
		engine: 'r-object',
		repo,
		commit,
		version,
		measured,
		categories: [documentedCategory(results, documented, probes, apart, { scored, installed, root, tests, board, scenes }), ...(scenes ? [scenes.category, ...(scenes.extra ?? [])] : []), {
			id: 'rendering',
			name: 'Rendering rules',
			match: 'Single rules of how Roblox draws that r-object follows.',
			how: [
				"Each case draws a small scene that shows one rule, such as how fog fades with distance. It matches when r-object's pixels agree with a Roblox Studio recording of the same scene, within the limits the case sets.",
				...(automated ? [automationNote(automated, groups.reduce((n, g) => n + g.failing.length + g.match, 0), 'compared cases')] : []),
				...onPcNote(groups),
			],
			groups,
		}],
	};
	return { data, results: scenes ? { schema: SCHEMA, engine: 'r-object', commit, categories: { scenes: scenes.results } } : null };
}

const USAGE = 'usage: collect.mjs --logs <dir> --out <parity.json> [--board <board.json> --results <results.json>] [--repo <owner/name>] [--commit <sha>] [--scored <dir>]';

async function main(argv) {
	const opts = { repo: process.env.GITHUB_REPOSITORY, commit: process.env.GITHUB_SHA };
	for (let i = 0; i < argv.length; i += 2) opts[argv[i].replace(/^--/, '')] = argv[i + 1];
	if (!opts.logs || !opts.out || !opts.repo || !opts.commit || !opts.board !== !opts.results) throw new Error(USAGE);
	const board = opts.board ? JSON.parse(readFileSync(opts.board, 'utf8')) : null;
	const installed = loadInstalled({ root: ROOT, pins: {}, sources: sourcesOf(), publicText: await exportedText(ROOT).catch((error) => (console.error(`collect: ${error.message}: the records are checked against this checkout's files as they are`), null)) });
	for (const s of installed?.stale ?? []) console.error(`collect: the record of ${s.group} is out of date (${s.why}): its ${s.cases.length} cases aren't measured until check-installed.mjs runs again`);
	const { data, results } = collect(readLogs(opts.logs), { repo: opts.repo, commit: opts.commit, board, scored: opts.scored ? readScored(opts.scored) : null, installed });
	writeFileSync(opts.out, `${JSON.stringify(data, null, '\t')}\n`);
	if (results) writeFileSync(opts.results, `${JSON.stringify(results)}\n`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	main(process.argv.slice(2)).catch((error) => { console.error(error.message); process.exit(1); });
}
