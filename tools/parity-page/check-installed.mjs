#!/usr/bin/env node
// Runs r-object's parity cases that need a Roblox install, on a PC that has one, and writes what they found to
// data/parity/installed.json (installed.mjs), which the parity page counts them from:
//
//   node tools/parity-page/check-installed.mjs --studio <version>          (the groups that are out of date or not recorded yet)
//   node tools/parity-page/check-installed.mjs --studio <version> --all    (every group; --group <id> one)
//   node tools/parity-page/check-installed.mjs --list                      (which groups are current and why others are not; runs nothing)
//
// <version> is the installed Studio's, as its About window gives it. The checkout must be committed, so the file can say what ran.
// The cases are the tests of scenes lit by Roblox's default sky (render/recorded_scenes.rs, `Shot::installed`): the command runs
// their test modules with R_OBJECT_REQUIRE_INSTALL=1, so a missing install fails, and counts a case only where its test wrote the
// comparison it made (R_OBJECT_INSTALLED_RECORD). R_OBJECT_CARGO names a program that takes cargo's arguments in its place; it is run in
// the checkout's folder. R_OBJECT_ROBLOX_CONTENT names the install to read, where a PC has several.
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { docTests, documentedCategory, measuredGroup, measuredModules, readLogs, readScored, sourceTests } from './collect.mjs';
import { INSTALLED_FILE, NEEDS, SCHEMA, installedGroup, installedProblems, loadInstalled, readInstalled } from './installed.mjs';
import { SOURCES, exportedText, groupId, ruleGroupId, sourcesOf } from './installed-sources.mjs';
import { reasonText } from './states.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const SRC = 'crates/r-object/src';
const HERE = 'tools/parity-page';

// The documented test modules and the measured rules', each by its path in the test names, with its file under the crate's source
export const testModules = (root = ROOT) => [...docTests(root), ...measuredModules(root).map(([module]) => [`render::${module}`, `render/${module}.rs`])];

// The test modules with a scene that needs an install: their files make one with Shot::installed
export function modules(root = ROOT, tests = testModules(root)) {
	return tests.filter(([, file]) => /\bShot::installed(?:_through_its_camera|_at)?\(/.test(readFileSync(join(root, SRC, file), 'utf8'))).map(([module]) => module);
}

// A run's record by group: each group's cases that need an install, as `results` (the tests' outcomes) and `scored` (the comparisons
// they wrote) have them. Without `scored` every such case reads "not run", which names them without running anything.
export function records(results, scored) {
	const read = (file) => JSON.parse(readFileSync(join(ROOT, HERE, file), 'utf8'));
	const documented = read('documented.json');
	const category = documentedCategory(results, documented, read('probes.json'), read('not-rendered.json'), { scored, installRun: true });
	// (a case that did not run is in the group's `notMeasured` (installed.mjs withInstalled), no longer among its misses: it needs an
	// install like the ones that ran)
	const unrun = (g) => (g.notMeasured ?? []).filter((c) => c.reason === 'needs-roblox').map(({ reason, ...c }) => ({ ...c, needs: NEEDS, not_run: true, note: reasonText('notMeasured', reason) }));
	const needing = (g) => ({ failing: [...g.failing.filter((c) => c.needs === NEEDS), ...unrun(g)], passing: g.passing.filter((c) => c.needs === NEEDS) });
	const rules = measuredModules(ROOT).filter(([module]) => [...results.keys()].some((test) => test.startsWith(`render::${module}::`))).map(([module, name]) => {
		const path = `${SRC}/render/${module}.rs`;
		return [ruleGroupId(module), needing(measuredGroup(module, name, path, readFileSync(join(ROOT, path), 'utf8'), results, { scored, installRun: true }).group)];
	});
	return Object.fromEntries([...documented.areas.map((area, at) => [groupId(area.id), needing(category.groups[at])]), ...rules].filter(([, g]) => g.failing.length + g.passing.length));
}

// Every test of the modules that need an install, as passed: what `records` names the cases from before any has run
export function named(root = ROOT) {
	const results = new Map();
	const needing = modules(root);
	for (const [module, file] of testModules(root).filter(([module]) => needing.includes(module))) {
		for (const t of sourceTests(readFileSync(join(root, SRC, file), 'utf8'))) results.set(`${module}::${t.fn}`, t.ignore ? 'ignored' : 'ok');
	}
	return results;
}

// The groups to run: every one, the one asked for, or those with no current record
export function toRun(installed, ids, { all, only } = {}) {
	if (only && !ids.includes(only)) throw new Error(`no group ${only}: ${ids.join(', ') || 'no test needs an install'}`);
	return ids.filter((id) => (only ? id === only : all || !installed?.groups[id]));
}

async function main(argv) {
	const opts = {};
	for (let i = 0; i < argv.length; i++) {
		if (argv[i] === '--list' || argv[i] === '--all') opts[argv[i].slice(2)] = true;
		else if (argv[i] === '--studio' || argv[i] === '--group') opts[argv[i].slice(2)] = argv[++i];
		else throw new Error(`unknown argument ${argv[i]}`);
	}
	const publicText = await exportedText(ROOT);
	const installed = loadInstalled({ root: ROOT, pins: {}, sources: sourcesOf(), publicText });
	const ids = Object.keys(records(named(), null));
	// (no group at all, with test modules that need an install, is a fault here, never "every group is current")
	if (!ids.length && modules().length) throw new Error(`${modules().join(', ')} need an install, and no group was found for their cases`);
	const run = toRun(installed, ids, { all: opts.all, only: opts.group });
	if (opts.list) {
		for (const [id, g] of Object.entries(installed?.groups ?? {})) console.log(`current: ${id}: ${Object.keys(g.cases).length} cases (Studio ${g.studio}, ${g.date}, ${g.commit.slice(0, 7)})`);
		for (const s of installed?.stale ?? []) console.log(`out of date: ${s.group}: ${s.cases.length} cases: ${s.why}`);
		for (const id of run) if (!installed?.stale.some((s) => s.group === id)) console.log(`not recorded: ${id}`);
		return;
	}
	if (!/^\d+\.\d+\.\d+\.\d+$/.test(opts.studio ?? '')) throw new Error('usage: check-installed.mjs --studio <version, such as 0.751.630.7511057> [--all | --group <id>] | --list');
	if (!run.length) return console.log('every group is current');
	const git = (...args) => execFileSync('git', ['-C', ROOT, ...args], { encoding: 'utf8' }).trim();
	const dirty = git('status', '--porcelain', '--', 'crates', 'fixtures', HERE);
	if (dirty) throw new Error(`commit these first, so the file can name what ran:\n${dirty}`);
	const dir = mkdtempSync(join(tmpdir(), 'r-object-installed-'));
	try {
		// (a failing test is a result, so cargo's exit code decides nothing: each case's own line does)
		const test = ['test', '--release', '--locked', '--no-fail-fast', '-p', 'r-object', '--lib', '--', ...modules().map((module) => `${module}::`)];
		const env = { ...process.env, R_OBJECT_REQUIRE_INSTALL: '1', R_OBJECT_INSTALLED_RECORD: join(dir, 'scored') };
		const cargo = process.env.R_OBJECT_CARGO;
		const ran = cargo ? spawnSync(`${cargo} ${test.map((a) => JSON.stringify(a)).join(' ')}`, { cwd: ROOT, encoding: 'utf8', shell: true, env, maxBuffer: 1 << 28 }) : spawnSync('cargo', test, { cwd: ROOT, encoding: 'utf8', env, maxBuffer: 1 << 28 });
		if (ran.error) throw ran.error;
		process.stderr.write(ran.stderr ?? '');
		mkdirSync(join(dir, 'logs'));
		mkdirSync(join(dir, 'scored'), { recursive: true });
		writeFileSync(join(dir, 'logs', 'run.log'), ran.stdout ?? '');
		const found = records(readLogs(join(dir, 'logs')), readScored(join(dir, 'scored')));
		const from = { root: ROOT, commit: git('rev-parse', 'HEAD'), pins: {}, studio: opts.studio, date: new Date().toISOString().slice(0, 10) };
		// (the groups not run keep their entries, out of date ones too, so --list goes on saying why)
		const groups = { ...(readInstalled(ROOT)?.groups ?? {}) };
		for (const id of run) {
			const record = found[id];
			if (!record) throw new Error(`${id}: its tests gave no result (cargo exit ${ran.status}): nothing is written`);
			// (a test that failed without a comparison never got to its scene: no install, a map that would not load, a broken test)
			const blind = record.failing.filter((c) => !c.not_run && !c.numbers);
			if (blind.length) throw new Error(`${id}: ${blind.length} tests failed before they compared anything (${blind.slice(0, 3).map((c) => c.name).join(', ')}): nothing is written`);
			groups[id] = installedGroup(id, record, { ...from, sources: SOURCES, publicText });
			const cases = Object.values(groups[id].cases);
			console.log(`${id}: ${cases.filter((c) => c.result === 'pass').length} of ${cases.length} pass`);
		}
		const data = { schema: SCHEMA, repo: 'r-object', groups: Object.fromEntries(Object.entries(groups).filter(([id]) => ids.includes(id)).sort(([a], [b]) => (a < b ? -1 : 1))) };
		const problems = installedProblems(data);
		if (problems.length) throw new Error(problems.join('\n'));
		mkdirSync(dirname(join(ROOT, INSTALLED_FILE)), { recursive: true });
		writeFileSync(join(ROOT, INSTALLED_FILE), `${JSON.stringify(data, null, '\t')}\n`);
		console.log(`${INSTALLED_FILE} written; commit it`);
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	main(process.argv.slice(2)).catch((error) => {
		console.error(error.message);
		process.exit(1);
	});
}
