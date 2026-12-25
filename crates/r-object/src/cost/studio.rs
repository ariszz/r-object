//! `r-object cost --check`: the same views measured in the capture Studio by Roblox's own counters
//! (`Stats.SceneDrawcallCount` and `SceneAnalysisService:GetTriangleCompositionAsync`, which work in
//! Studio's edit mode as in play: measured both ways, notes/cost.md "Measuring"), beside the model's.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::Count;
use crate::render::camera::Camera;
use crate::studio::compare::CaptureSession;

/// What Studio counted from one camera.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Measured {
	/// `Stats.SceneDrawcallCount` / `SceneTriangleCount`: every pass, shadows among them.
	pub scene: Count,
	pub shadows: Count,
	/// Per pass as SceneAnalysisService names them.
	pub passes: BTreeMap<String, Count>,
}

impl Measured {
	/// Every pass but Shadows (as the model's `total`).
	pub fn total(&self) -> Count {
		let mut total = Count::default();
		for (pass, count) in &self.passes {
			if pass != "Shadows" && pass != "UI2D" {
				total.add(count.draws, count.triangles);
			}
		}
		total
	}
}

/// Frames to let Studio build its clusters after the camera moves (the first frames after a change
/// count parts not yet in their batches: probes measured 20 frames after building).
const SETTLE_FRAMES: u32 = 30;

const MEASURE: &str = r#"local RunService = game:GetService("RunService")
local Stats = game:GetService("Stats")
local drawn = 0
for _ = 1, __FRAMES__ do
	RunService.RenderStepped:Wait()
	drawn = math.max(drawn, Stats.RenderCPUFrameTime)
end
-- a Studio whose window is covered stops drawing: its counters stay as they were
if drawn <= 0 then error("the capture Studio is not drawing (its window is covered or minimized): its counts would be stale") end
local passes = {}
local composition = game:GetService("SceneAnalysisService"):GetTriangleCompositionAsync()
for _, child in composition.Children or {} do
	passes[child.Name] = { draws = child.Sizes.Drawcalls, triangles = child.Sizes.Triangles }
end
return game:GetService("HttpService"):JSONEncode({
	scene = { draws = Stats.SceneDrawcallCount, triangles = Stats.SceneTriangleCount },
	shadows = { draws = Stats.ShadowsDrawcallCount, triangles = Stats.ShadowsTriangleCount },
	passes = passes,
})"#;

/// Seconds to wait for the scene's emitters to fill (r-object counts their steady state; Studio's start
/// emitting when the model is loaded): their longest Lifetime, at most 10.
const LIFETIMES: &str = r#"local longest = 0
for _, emitter in workspace.RObjectCapture:GetDescendants() do
	if emitter:IsA("ParticleEmitter") and emitter.Enabled and emitter.Rate > 0 then longest = math.max(longest, emitter.Lifetime.Max) end
end
return math.min(longest, 10)"#;

/// Measures each camera in a capture session that holds the scene (its model, materials and
/// lighting already set), once its emitters have run their longest lifetime.
pub fn measure(session: &mut CaptureSession, cameras: &[(String, Camera)]) -> Result<Vec<(String, Measured)>> {
	if let Some(studio) = session.studio.as_deref_mut() {
		let seconds: f64 = studio.luau(LIFETIMES)?.trim().parse().unwrap_or(0.0);
		std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
	}
	let mut measured = Vec::new();
	for (name, camera) in cameras {
		session.set_camera(camera)?;
		let studio = session.studio.as_deref_mut().context("--check needs the capture Studio (r-object studio open)")?;
		let text = studio.luau(&MEASURE.replace("__FRAMES__", &SETTLE_FRAMES.to_string())).with_context(|| format!("measuring view {name}"))?;
		let value: Measured = serde_json::from_str(text.trim()).with_context(|| format!("view {name}: {text}"))?;
		measured.push((name.clone(), value));
	}
	Ok(measured)
}

/// Loads a model into the capture place's `Workspace.RObjectCapture` for a cost check, unless the same
/// bytes are there already, and waits (in short calls: a whole map's assets take minutes, longer
/// than one MCP call may) until Studio has fetched what it draws.
pub fn load(studio: &mut crate::studio::CaptureStudio, model: &[u8]) -> Result<()> {
	let key = format!("{:016x}", super::meshes::fnv(model));
	let loaded = studio.luau(&format!("local folder = workspace:FindFirstChild(\"RObjectCapture\") return tostring(folder and folder:GetAttribute(\"RObjectCostModel\") == \"{key}\")"))?;
	if loaded.trim() != "true" {
		let id = studio.id.clone();
		studio.mcp.upload(&id, "__r_object_model", model)?;
		studio
			.luau(&format!(
				"{}
local old = workspace:FindFirstChild(\"RObjectCapture\") if old then old:Destroy() end
local folder = Instance.new(\"Folder\")
folder.Name = \"RObjectCapture\"
for _, instance in game:GetService(\"SerializationService\"):DeserializeInstancesAsync(_G.__r_object_model) do instance.Parent = folder end
_G.__r_object_model = nil
folder:SetAttribute(\"RObjectCostModel\", \"{key}\")
folder.Parent = workspace
return #folder:GetDescendants()",
				crate::studio::compare::HIDE_OVERLAYS
			))
			.context("loading the model into the capture Studio")?;
	}
	let start = std::time::Instant::now();
	loop {
		let queue: u64 = studio.luau("task.wait(2) return game:GetService(\"ContentProvider\").RequestQueueSize")?.trim().parse().unwrap_or(0);
		if queue == 0 {
			break;
		}
		if start.elapsed().as_secs() > 900 {
			eprintln!("r-object: the capture Studio still fetches {queue} assets after 15 minutes; measuring anyway");
			break;
		}
	}
	// meshes and textures reach the image a few frames after they arrive
	std::thread::sleep(std::time::Duration::from_secs(3));
	Ok(())
}
