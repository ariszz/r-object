// moved.rbxlx: a floor and three parts; an emitter and an attachment with a light in the first go into the others at 0.5 s, and a ball comes from
// ReplicatedStorage into a Folder. At 1 s the emitter and the light are set. `node scene.mjs` writes it and its playback, moved.json.
import fs from "node:fs";
let id = 0;
const cf = (x, y, z) => `<CoordinateFrame name="CFrame"><X>${x}</X><Y>${y}</Y><Z>${z}</Z><R00>1</R00><R01>0</R01><R02>0</R02><R10>0</R10><R11>1</R11><R12>0</R12><R20>0</R20><R21>0</R21><R22>1</R22></CoordinateFrame>`;
const item = (cls, name, props = "", kids = "") => `<Item class="${cls}" referent="R${id++}"><Properties><string name="Name">${name}</string>${props}</Properties>${kids}</Item>`;
const part = (name, x, y, size, kids = "", more = "") => item("Part", name, `${cf(x, y, 0)}<bool name="Anchored">true</bool><Vector3 name="size"><X>${size[0]}</X><Y>${size[1]}</Y><Z>${size[2]}</Z></Vector3><token name="Material">272</token><Color3uint8 name="Color3uint8">4288914339</Color3uint8>${more}`, kids);
const seq = v => `0 ${v} 0 1 ${v} 0 `;
const dust = item("ParticleEmitter", "Dust", `<float name="Rate">40</float><NumberRange name="Speed">3 3 </NumberRange><NumberRange name="Lifetime">0.8 0.8 </NumberRange><NumberSequence name="Size">${seq(0.4)}</NumberSequence><NumberSequence name="Transparency">${seq(0)}</NumberSequence><ColorSequence name="Color">0 1 0.2 0.1 0 1 1 0.2 0.1 0 </ColorSequence><float name="LightEmission">0</float><float name="LightInfluence">0</float><Vector2 name="SpreadAngle"><X>0</X><Y>0</Y></Vector2>`);
const lamp = item("Attachment", "Lamp", cf(0, 2, 2), item("PointLight", "Light", `<float name="Brightness">1</float><float name="Range">10</float><Color3 name="Color"><R>1</R><G>0.2</G><B>0.1</B></Color3>`));
const world = part("Floor", 6, -1, [24, 1, 8]) + part("From", 0, 0, [2, 1, 2], dust + lamp) + part("Into", 6, 0, [2, 1, 2]) + part("Other", 12, 0, [2, 1, 2]) + item("Folder", "Effects");
const ball = part("Ball", 9, 3, [2, 2, 2], "", `<token name="shape">0</token>`);
fs.writeFileSync("moved.rbxlx", `<roblox version="4">${item("Workspace", "Workspace", "", world)}${item("Lighting", "Lighting")}${item("ReplicatedStorage", "ReplicatedStorage", "", ball)}</roblox>`);
const blue = [0.1, 0.4, 1];
fs.writeFileSync("moved.json", JSON.stringify({ actions: [
	{ at: 0.5, target: "Workspace.From.Dust", parent: "Workspace.Into" }, { at: 0.5, target: "Workspace.From.Lamp", parent: "Workspace.Other" }, { at: 0.5, target: "ReplicatedStorage.Ball", parent: "Workspace.Effects" },
	{ at: 1, target: "Workspace.From.Dust", set: { Color: blue, Size: 0.9, Speed: [7, 7] } }, { at: 1, target: "Workspace.From.Lamp.Light", set: { Color: blue, Brightness: 4 } },
] }));
