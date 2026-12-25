// The scene board's part of the parity page (tools/board/README.md): board.json as the Scenes and Night skies categories of
// parity.json and the scenes' results, for tools/parity-page/collect.mjs. Each scene's results are the checks of the board's rule:
// r-object draws a picture of Roblox's size, and in every tile it has no more pixels past the recordings' noise floor than
// the recordings' own differences allow there and is no further from the recordings than they are from each other;
// a scene where the recordings vary has a fourth, its windows' fit, or its textured parts' figures where its textures move, and a night scene
// whose other checks pass has one of its stars. Its frames are the page's pictures of it.
//
// board.json holds board.py's own words. A scene it can't compare gets a reason of the page's list here (REASONS), and a text this
// file doesn't know stops the collect, so that no other wording reaches the page.
import { automationNote, notMeasured } from '../parity-page/states.mjs';

const SHARE_DIGITS = 2;
// board.py's rule (TILE, COUNT_K, COUNT_C, DIST_K, DIST_A, and for scenes where the client varies FIT_K, FIT_A,
// FIT_FAILING, FIT_MEDIAN there)
const TILE = 64;
const COUNT_K = 3;
const COUNT_C = 16;
const DIST_K = 1.5;
const DIST_A = 2;
const FIT_K = 3;
const FIT_A = 2;
const FIT_FAILING = 0.1;
const FIT_MEDIAN = 1.2;

// A scene that differs is close when the difference is hard to see: no square is further from the recordings on average than a
// matching scene's may be, nearly every pixel is within a few levels of them, and none is far off. Pixels can't say that of a scene
// where Roblox places its textures anew each time, nor of one that differs for a reason of its own (a picture that is missing, the stars of a night sky).
const CLOSE_LEVELS = 8;
const CLOSE_SHARE = 0.999;
const CLOSE_MOST = 32;
export const isClose = (c) => c.status === 'differs' && !c.reason && !c.fit && !c.stars?.outside && c.tiles?.far === 0 && c.within8 >= CLOSE_SHARE && c.maxPast <= CLOSE_MOST;

// A share as a percentage with two significant digits (or `digits`): 0.001636 is "0.16%"
export function percent(share, digits = SHARE_DIGITS) {
	return share === 0 ? '0%' : `${Number((share * 100).toPrecision(digits))}%`;
}

// The case's results: what the board checks, and what r-object does in place of the checks it fails
export function caseResults(c) {
	const [w, h] = c.size ?? [c.frames?.[0]?.width, c.frames?.[0]?.height];
	const lines = [
		`Draws the ${w} x ${h} picture`,
		`Pixels that are off, in every ${TILE} px square: at most ${COUNT_C}, plus ${COUNT_K} for each pixel around it that differs between Roblox's recordings`,
		`Average distance from Roblox's colours, in every ${TILE} px square: at most ${DIST_A} of 255, plus ${DIST_K} times the distance between Roblox's recordings`,
	];
	const differ = [];
	const fit = c.fit;
	if (fit) {
		// (a scene where the recordings vary, its windows fitted at any shift: README.md "When the client varies")
		lines.push(`Where Roblox's recordings differ from each other, small windows compared where they fit best: at most ${percent(FIT_FAILING)} of ${fit.windows} fit worse than ${FIT_K} times the recordings' own fit plus ${FIT_A} of 255, and the middle one at most ${FIT_MEDIAN} times`);
	}
	const textures = c.textures, texturesAt = lines.length;
	if (textures) {
		// (a scene whose textures Roblox places anew every time: README.md "Textures that move"; the lines above are the rest of the picture)
		lines.push(`On its textured parts, the material's texture in one placement, as strong, as detailed and as bright as in ${textures.pictures} of Roblox's pictures, by how much those differ`);
	}
	// (a night scene's stars, which leave the pixels' checks: README.md "Night skies". They are compared once the rest of the picture passes)
	const stars = c.stars?.checks;
	if (stars) lines.push("The stars as a whole: how many there are, how bright and how large they are and how they are spread over the sky, as close as Roblox's recordings are to each other");
	const wrong = c.stars?.outside;
	if (wrong) differ.push([lines.length - 1, `They differ in ${wrong.join(', ')}`]);
	else if (c.reason && !textures?.outside.length) {
		differ.push(...lines.map((_, i) => [i, i === 0 ? differsText(c.reason, `${c.group}/${c.name}`) : null]));
	} else {
		const s = c.tiles;
		if (s.crowded) differ.push([1, `Too many in ${s.crowded} of ${s.count} squares: up to ${count(s.mostPast[0])}, where ${Math.floor(s.mostPast[1])} may be off`]);
		if (s.far) differ.push([2, `Too far in ${s.far} of ${s.count} squares: up to ${s.furthest[0]} of 255, where ${s.furthest[1]} is allowed`]);
		if (fit && (fit.failing > FIT_FAILING * fit.windows || fit.median > FIT_MEDIAN)) differ.push([3, `${fit.failing} of ${fit.windows} windows fit worse than that, and the middle one fits ${fit.median} times as badly as the recordings do`]);
		if (textures?.outside.length) differ.push([texturesAt, texturesText(textures.outside, `${c.group}/${c.name}`)]);
	}
	if ((c.status === 'matches') !== (differ.length === 0)) {
		throw new Error(`board: ${c.group}/${c.name} is scored ${c.status}, but its checks say otherwise: run the board again`);
	}
	return { lines, differ, ...(c.frames?.length ? { frames: c.frames } : {}) };
}

// Why a scene of a status other than these two isn't measured, as a reason of the page's list (../parity-page/states.mjs):
// a list of [text board.json gives, reason], the first that fits. A scene set apart without a text of this list stops the collect.
const SCORED = new Set(['matches', 'differs']);
const ANY = /^/;
const REASONS = {
	// (the client's own takes differ too widely for pixels to decide it)
	varies: [[ANY, 'recordings-disagree']],
	// (the client was still changing when its frames were taken)
	unsettled: [[ANY, 'recording-unclear']],
	// (fewer than two takes of it; one with none at all has no recording: away)
	uncaptured: [[ANY, 'one-recording']],
	// (its takes may lack a texture: no two of them have a log that shows it loaded, README.md "Checked textures", or nothing shows it at all)
	unchecked: [[ANY, 'textures-unconfirmed']],
	// (it was changed after it was recorded, and has no pictures)
	stale: [[ANY, 'test-changed']],
	excluded: [
		[/^its texture shows too faintly\b/, 'random-textures'],
		[/^texture load unverified\b/, 'textures-unconfirmed'], // (set apart by hand: a take recorded without its textures)
		[/^too few stars in view\b/, 'recording-unclear'],
		[/\btakes( show| disagree)\b/, 'recordings-disagree'],
	],
};
function away(c, where) {
	const reason = c.status === 'uncaptured' && c.takes === 0 ? 'no-recording' : (REASONS[c.status] ?? []).find(([text]) => text.test(c.reason ?? ''))?.[1];
	if (!reason) throw new Error(`board: ${c.group}/${c.name} has status ${c.status}${c.reason ? `, "${c.reason.slice(0, 80)}"` : ''}, which tools/board/page.mjs has no reason for: add it to REASONS, or run the board again`);
	return notMeasured({ name: c.name, path: where }, reason);
}

// What the page says of a scene that differs for a reason of its own, beside its checks: [text board.json gives, sentence]
const DIFFERS = [
	[/^r-object drew nothing\b/, 'r-object drew no picture'],
	[/r-object's script stopped before the scene was finished\b/, 'r-object stopped before the scene was finished'],
	[/^the client's takes differ on many pixels\b.*\br-object differs from them outside those pixels too\b/, "r-object's picture also differs where Roblox's recordings agree with each other"],
	[/^r-object draws (more|less) fine detail\b/, (m) => `r-object draws ${m[1]} fine detail than Roblox's recordings show`],
];
function differsText(reason, name) {
	for (const [shape, say] of DIFFERS) {
		const m = shape.exec(reason);
		if (m) return typeof say === 'string' ? say : say(m);
	}
	throw new Error(`board: ${name} differs with "${reason.slice(0, 80)}", which tools/board/page.mjs has no sentence for: add it to DIFFERS`);
}

// What the page says of textured parts whose figures lie outside Roblox's own spread (tools/board/textures.py), figure by figure
const TEXTURE_FIGURES = {
	share: "its pattern isn't the material's texture at Roblox's size, direction and place",
	whole: "its pattern isn't the material's texture at Roblox's size, direction and place",
	left: "it shows a pattern the material's texture doesn't have",
	mix: 'its colour, relief or shine is too strong or too weak',
	fine: 'it has too much or too little fine detail',
	mid: 'it has too much or too little medium-sized detail',
	coarse: 'it has too much or too little coarse detail',
	light: 'its brightness or colour is off',
	tone: 'the brightness or colour of an area is off',
};
function texturesText(outside, name) {
	const said = outside.map((f) => {
		if (!TEXTURE_FIGURES[f]) throw new Error(`board: ${name} is off in "${f}", which tools/board/page.mjs has no words for: add it to TEXTURE_FIGURES`);
		return TEXTURE_FIGURES[f];
	});
	return `On its textured parts, ${[...new Set(said)].join('; ')}`;
}

// The sources whose frames may score a scene: an unmodified Roblox Studio recorded through its public API (r-interface's
// studio-harness), or recordings maintainers made with our own automation tool (CONTRIBUTING.md "Sources"), which the page
// names as such. board.json names its client's source in `client.source`.
export const AUTOMATION = 'studio-automation';
export const ALLOWED_SOURCES = ['studio-public-api', AUTOMATION];

// What the page calls a group of scenes, where that is more than its title in board.json (which its page's address keeps)
const TITLES = {
	'Technology x LightingStyle x PrioritizeLightingQuality': 'Lighting technology and style',
	'Pairwise fuzz across domains': 'Random combinations',
	'Not emulated yet': 'Terrain and water',
};
const titled = (name) => ({ name, ...(TITLES[name] ? { title: TITLES[name] } : {}) });
const groupFile = (id) => `tools/board/groups/${id.replaceAll('-', '_')}.py`;
const count = (n) => n.toLocaleString('en-US');
// What recorded a case: it names its recorder where that isn't the board's
function sourcesOf(board) {
	const others = new Map((board.otherClients ?? []).map((o) => [o.id, o.source]));
	return (c) => others.get(c.client) ?? board.client.source;
}
const versionOf = (board) => /\d+\.\d+/.exec(board.client.studio)?.[0];

// The Scenes category and its results, from board.json. A scene the recordings can't settle isn't measured: it counts in the total
// with its reason, and never as a match. A board whose client is not an allowed source measures nothing: no scene of it is, and there
// are no results.
export function boardCategory(board) {
	const allowed = ALLOWED_SOURCES.includes(board.client?.source);
	const groups = [];
	const results = {};
	for (const { id, title } of board.groups) {
		const path = groupFile(id);
		const cases = board.cases.filter((c) => c.group === id);
		if (!cases.length) continue;
		const failing = [], passing = [], waiting = [];
		if (allowed) results[title] = {};
		for (const c of cases) {
			if (!allowed) waiting.push(notMeasured({ name: c.name, path }, 'old-source'));
			else if (!SCORED.has(c.status)) waiting.push(away(c, path));
			else {
				const r = caseResults(c);
				results[title][c.name] = r;
				if (r.differ.length) failing.push({ name: c.name, path, match: r.lines.length - r.differ.length, total: r.lines.length, ...(isClose(c) ? { close: true } : {}) });
				else passing.push({ name: c.name, path });
			}
		}
		groups.push({ ...titled(title), total: cases.length, match: passing.length, failing, passing, ...(waiting.length ? { notMeasured: waiting } : {}) });
	}
	const category = { id: 'scenes', name: 'Scenes', match: 'Scenes r-object draws the same as Roblox.' };
	if (!allowed) return { category: { ...category, groups }, results };

	const sources = sourcesOf(board);
	const compared = board.cases.filter((c) => SCORED.has(c.status));
	const automation = compared.filter((c) => sources(c) === AUTOMATION).length;
	const differs = compared.filter((c) => c.status === 'differs');
	const close = differs.filter(isClose).length;
	// (the rule's check, tried on Roblox itself: how often a fresh recording passes it, on the scenes held out of the rule's
	// calibration where the board has them, else on all that have that take; the most r-object could expect)
	const tried = board.clientCheck?.heldOut ?? board.clientCheck;
	const quality = new Set(board.cases.map((c) => c.quality ?? 21));
	return {
		extra: columnCategories(board),
		category: {
			...category,
			...(versionOf(board) ? { roblox: `Roblox Studio ${versionOf(board)}` } : {}),
			how: [
				`Each scene is built by a script. Roblox and r-object draw it from the same camera${quality.has(21) ? `, at quality level 21${quality.size > 1 ? ' except in the scenes about quality levels' : ''}` : ''}, and the two pictures are compared pixel by pixel.`,
				"Roblox doesn't draw a scene exactly alike each time, so every scene is recorded at least twice. It matches when, in every part of the picture, r-object is about as close to the recordings as they are to each other.",
				...(board.cases.some((c) => c.stars) ? ["Roblox places the stars of a night sky anew each time, so they are left out of that and compared as a whole: how many there are, how bright, how large and how spread out. A night scene matches when its stars and the rest of the picture both do."] : []),
				...(automation ? [automationNote(automation, compared.length, 'compared scenes')] : []),
				...(tried ? [`We tried the rule on Roblox itself: a further recording, compared with the others in the same way, matches in ${count(tried.matches)} of ${count(tried.scored)} scenes.`] : []),
				...(close ? [`A scene is close when it misses that rule by too little to see. In every part of the picture, r-object's colours are on average as near to Roblox's as in a scene that matches, at least ${percent(CLOSE_SHARE, 3)} of the pixels are within ${CLOSE_LEVELS} of 255, and none is off by more than ${CLOSE_MOST} beyond what the recordings differ by. A close scene doesn't count in the share.`] : []),
			],
			groups,
		},
		results,
	};
}

// The board's columns (board.json `columns`): each its own category beside Scenes, never merged into its count, with the name and
// the sentences the page gives it. The night skies are scenes of the board, each with the verdict it has there (board.py night_column). A column this list doesn't have stops the collect.
const COLUMNS = {
	'scenes-stars': {
		name: 'Night skies',
		match: 'Night scenes r-object draws the same as Roblox, stars included.',
		how: [
			'Roblox places the stars anew each time, so no two recordings have them in the same spots. These scenes compare how many stars there are, how bright and how large they are, and how they are spread over the sky. The rest of the picture is compared pixel by pixel, as in Scenes.',
			"A scene matches when both parts do: the rest of the picture, and r-object's stars, which must be as close to Roblox's recordings as those are to each other. We tried the star rule on Roblox itself: 168 of 175 further recordings pass it.",
			'Every one of these scenes is in Scenes too, with the same result.',
		],
	},
};
function columnCategories(board) {
	const sources = sourcesOf(board);
	const close = new Set(board.cases.filter(isClose).map((c) => `${c.group}/${c.name}`));
	return (board.columns ?? []).map((col) => {
		const said = COLUMNS[col.id];
		if (!said) throw new Error(`board: tools/board/page.mjs has no name for the column ${col.id}: add it to COLUMNS`);
		const groups = [];
		let compared = 0, automation = 0;
		for (const { id, title } of board.groups) {
			const cases = col.cases.filter((c) => c.group === id);
			if (!cases.length) continue;
			const path = groupFile(id);
			const passing = cases.filter((c) => c.status === 'matches').map((c) => ({ name: c.name, path }));
			const failing = cases.filter((c) => c.status === 'differs').map((c) => ({ name: c.name, path, ...(close.has(`${c.group}/${c.name}`) ? { close: true } : {}) }));
			const waiting = cases.filter((c) => !SCORED.has(c.status)).map((c) => away(c, path));
			compared += cases.length - waiting.length;
			automation += cases.filter((c) => SCORED.has(c.status) && sources(c) === AUTOMATION).length;
			groups.push({ ...titled(title), total: cases.length, match: passing.length, failing, passing, ...(waiting.length ? { notMeasured: waiting } : {}) });
		}
		return {
			id: col.id, name: said.name, match: said.match, ...(versionOf(board) ? { roblox: `Roblox Studio ${versionOf(board)}` } : {}),
			how: [...said.how, ...(automation ? [automationNote(automation, compared, 'compared scenes')] : [])],
			groups,
		};
	});
}
