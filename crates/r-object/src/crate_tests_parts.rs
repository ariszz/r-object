//! The crate r-object-tests-parts, a part of r-object's library. Its modules are the files beside this one, and the modules of the
//! crates below it stand here under the same paths, so `crate::a::b` in a file means what it always meant. A new module inside
//! one of these goes into its parent's file, a new one beside them goes here and, for other crates, into theirs (lib.rs: the package's).
#![cfg(test)]
#![allow(unexpected_cfgs)]

#[cfg(test)]
pub use r_object_base::apng;
pub mod audio {
    #[cfg(test)]
    pub use r_object_video::audio::*;
    #[cfg(test)]
    mod tests;
    #[allow(unused_imports)]
    pub(crate) use std::sync::Arc;
    #[allow(unused_imports)]
    pub(crate) use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_base::mixer_rules::{Channels, Frame, GAIN_RAMP, RollOffMode, Vec3};
    #[allow(unused_imports)]
    pub(crate) use std::process::{Command, Stdio};
    #[allow(unused_imports)]
    pub(crate) use foldhash::{HashMap, HashMapExt};
    #[allow(unused_imports)]
    pub(crate) use std::path::{Path, PathBuf};
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_video::video::VideoFormat;
    #[allow(unused_imports)]
    pub(crate) use crate::mixer_rules;
}
#[cfg(test)]
pub use r_object_base::budget;
#[cfg(test)]
pub use r_object_base::clean;
pub mod cost {
    #[cfg(test)]
    pub use r_object_cost::cost::*;
    pub mod memory {
        #[cfg(test)]
        pub use r_object_cost::cost::memory::*;
        #[cfg(test)]
        mod tests;
        #[allow(unused_imports)]
        pub(crate) use r_object_assets::Assets;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::cost::meshes::Meshes;
    }
}
#[cfg(test)]
pub use r_object_base::in_base;
#[cfg(test)]
pub use r_object_cost::inspect;
pub mod job {
    #[cfg(test)]
    pub use r_object_video::job::*;
}
#[cfg(test)]
pub use r_object_video::lint;
#[cfg(test)]
pub use r_object_base::lod;
#[cfg(test)]
pub use r_object_base::mixer_rules;
#[cfg(test)]
pub use r_object_base::mp4;
#[cfg(test)]
pub use r_object_base::nvenc;
#[cfg(test)]
pub use r_object_base::output;
#[cfg(test)]
pub use r_object_base::par;
#[cfg(test)]
pub use r_object_scene::quality;
pub mod render {
    #[cfg(test)]
    pub use r_object_render::render::*;
    pub mod ao {
        #[cfg(test)]
        pub use r_object_light::render::ao::*;
        #[cfg(test)]
        mod tests;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::pipelines::AO_NORMAL_FORMAT;
    }
    pub mod beams {
        #[cfg(test)]
        pub use r_object_effects::render::beams::*;
        #[cfg(test)]
        pub use r_object_render::render::beams::in_render;
        #[cfg(test)]
        mod tests;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::beams::Beam;
        #[allow(unused_imports)]
        pub(crate) use glam::Vec3;
    }
    pub mod bloom {
        #[cfg(test)]
        pub use r_object_light::render::bloom::*;
        #[cfg(test)]
        mod tests;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::environment::{Environment, PostEffect};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::quality::Quality;
    }
    pub mod composite {
        #[cfg(test)]
        pub use r_object_effects::render::composite::*;
        #[cfg(test)]
        pub use r_object_render::render::composite::in_render;
        #[cfg(test)]
        mod tests;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::character::{Composite, Layout};
    }
    pub mod detail {
        #[cfg(test)]
        pub use r_object_render::render::detail::*;
        #[cfg(test)]
        mod tests;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_effects::render::detail::in_effects::RETRY;
    }
    #[cfg(test)]
    pub use r_object_test_kit::render::docs_light_tests;
    #[cfg(test)]
    pub use r_object_test_kit::render::docs_meshes_tests;
    #[cfg(test)]
    pub use r_object_test_kit::render::docs_parts_tests;
    #[cfg(test)]
    pub use r_object_test_kit::render::documented_tests;
    pub mod environment {
        #[cfg(test)]
        pub use r_object_draw::render::environment::*;
    }
    #[cfg(test)]
    pub use r_object_test_kit::render::fixture_state;
    pub mod geometry {
        #[cfg(test)]
        pub use r_object_draw::render::geometry::*;
        #[cfg(test)]
        mod tests;
        #[allow(unused_imports)]
        pub(crate) use glam::Vec3;
    }
    pub mod gpu {
        #[cfg(test)]
        pub use r_object_draw::render::gpu::*;
        #[cfg(test)]
        mod cache_tests;
        #[allow(unused_imports)]
        pub(crate) use std::time::Duration;
    }
    pub mod gpu_scene {
        #[cfg(test)]
        pub use r_object_draw::render::gpu_scene::*;
        #[cfg(test)]
        mod tests;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::in_draw::InstanceData;
        #[allow(unused_imports)]
        pub(crate) use glam::{Mat4, Vec3};
        #[allow(unused_imports)]
        pub(crate) use bytemuck::Zeroable;
    }
    pub mod guis {
        #[cfg(test)]
        pub use r_object_effects::render::guis::*;
        #[cfg(test)]
        pub use r_object_render::render::guis::in_render;
        #[cfg(test)]
        mod tests;
        pub(crate) use r_object_render::render::Renderer;
        pub(crate) use r_object_render::render::guis::in_render::WindowGuis;
        pub use r_object_render::render::guis::in_render::FrameGuis;
        #[allow(unused_imports)]
        pub(crate) use std::sync::Arc;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::camera::Camera;
        #[allow(unused_imports)]
        pub(crate) use std::time::{Duration, Instant};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_gui::render::gui_files::{GUI_CHUNK, GuiImage};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::guis::in_scene::{Gui, GuiKind, ScreenArea, ViewportKind};
        #[allow(unused_imports)]
        pub(crate) use std::collections::HashMap;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::pipelines::OUTPUT_FORMAT;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::Scene;
        #[allow(unused_imports)]
        pub(crate) use glam::Vec3;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::in_scene::ViewRequest;
        #[allow(unused_imports)]
        pub(crate) use crate::render::r_interface;
    }
    pub mod highlights {
        #[cfg(test)]
        pub use r_object_light::render::highlights::*;
        #[cfg(test)]
        mod tests;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::Highlight;
    }
    pub mod ids {
        #[cfg(test)]
        pub use r_object_draw::render::ids::*;
        #[cfg(test)]
        mod tests;
    }
    pub mod indirect {
        #[cfg(test)]
        pub use r_object_light::render::indirect::*;
        #[cfg(test)]
        mod tests;
        #[allow(unused_imports)]
        pub(crate) use glam::{Affine3A, Mat4, Vec3};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::camera::Camera;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::megabuffer::{GeometryMegabuffer, MeshSlice};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::gpu::Gpu;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::pipelines::Maker;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::profile::Profile;
        #[allow(unused_imports)]
        pub(crate) use bytemuck::Zeroable;
    }
    pub mod kept_shadows {
        #[cfg(test)]
        pub use r_object_effects::render::kept_shadows::*;
        #[cfg(test)]
        pub use r_object_render::render::kept_shadows::in_render;
        #[cfg(test)]
        mod tests;
    }
    pub mod levels {
        #[cfg(test)]
        pub use r_object_light::render::levels::*;
        #[cfg(test)]
        mod tests;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_base::lod::Lod;
    }
    pub mod light_box {
        #[cfg(test)]
        pub use r_object_draw::render::light_box::*;
        #[cfg(test)]
        mod tests;
        #[allow(unused_imports)]
        pub(crate) use std::sync::Arc;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::camera::Camera;
        #[allow(unused_imports)]
        pub(crate) use parking_lot::Mutex;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::{Part, Scene};
        #[allow(unused_imports)]
        pub(crate) use glam::Vec3;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::in_scene::ViewRequest;
    }
    pub mod lightgrid {
        #[cfg(test)]
        pub use r_object_light::render::lightgrid::*;
        #[cfg(test)]
        pub(super) mod tests;
        #[allow(unused_imports)]
        pub(crate) use std::sync::Arc;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::lightgrid::in_scene::{Fill, fill};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::{Geometry, Part, Scene};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::light_box::LightBox;
        #[allow(unused_imports)]
        pub(crate) use glam::{Mat3A, Vec3, Vec3A};
        #[allow(unused_imports)]
        pub(crate) use crate::scene::extract::mesh_type;
    }
    pub mod live_gpu {
        #[cfg(test)]
        pub use r_object_render::render::live_gpu::*;
        #[cfg(test)]
        mod tests;
        #[allow(unused_imports)]
        pub(crate) use glam::{Affine3A, Vec3};
        #[allow(unused_imports)]
        pub(crate) use std::sync::Arc;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_effects::render::live_gpu::in_effects::{BoundsCache, emitter_strictly_outside_frustums};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_render::render::{ClipKept, Renderer};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::culling::Frustum;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::Highlight;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::particles::ParticleEmitter;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::texels::TextureUse;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::in_scene::ViewRequest;
        #[allow(unused_imports)]
        pub(crate) use anyhow::anyhow;
        #[allow(unused_imports)]
        pub(crate) use crate::render::{particles, prepared};
    }
    pub mod megabuffer {
        #[cfg(test)]
        pub use r_object_draw::render::megabuffer::*;
        #[cfg(test)]
        mod tests;
        #[allow(unused_imports)]
        pub(crate) use std::sync::Arc;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::geometry::{CpuMesh, Vertex};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::resources::{GpuMesh, GpuTexture};
        #[allow(unused_imports)]
        pub(crate) use parking_lot::Mutex;
    }
    pub mod nv12 {
        #[cfg(test)]
        pub use r_object_light::render::nv12::*;
        #[cfg(test)]
        mod tests;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::profile::Profile;
    }
    pub mod particles {
        #[cfg(test)]
        pub use r_object_effects::render::particles::*;
        #[cfg(test)]
        pub use r_object_render::render::particles::in_render;
        #[cfg(test)]
        pub(super) mod tests;
        #[allow(unused_imports)]
        pub(crate) use std::sync::Arc;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::camera::Camera;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_light::render::particles::in_light::LayersLoaded;
        #[allow(unused_imports)]
        pub(crate) use glam::{Mat4, Quat, Vec3};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::particles::ParticleEmitter;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::Scene;
        #[allow(unused_imports)]
        pub(crate) use std::collections::VecDeque;
    }
    pub mod pipelines {
        #[cfg(test)]
        pub use r_object_draw::render::pipelines::*;
        #[cfg(test)]
        mod tests;
    }
    #[cfg(test)]
    pub use r_object_test_kit::render::plain_frames;
    pub mod post {
        #[cfg(test)]
        pub use r_object_light::render::post::*;
        #[cfg(test)]
        mod tests;
    }
    pub mod prepared {
        #[cfg(test)]
        pub use r_object_light::render::prepared::*;
        #[cfg(test)]
        mod clip_tests;
        #[cfg(test)]
        mod retry_tests;
        #[cfg(test)]
        mod tests;
        #[allow(unused_imports)]
        pub(crate) use glam::{Affine3A, Vec3};
        #[allow(unused_imports)]
        pub(crate) use std::sync::Arc;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::{Geometry, Scene};
        #[allow(unused_imports)]
        pub(crate) use std::time::Instant;
    }
    pub mod prewarm {
        #[cfg(test)]
        pub use r_object_effects::render::prewarm::*;
        #[cfg(test)]
        mod tests;
        #[allow(unused_imports)]
        pub(crate) use std::sync::Arc;
    }
    pub mod r_interface {
        #[cfg(test)]
        pub use r_object_gui::render::r_interface::*;
        #[cfg(test)]
        mod tests;
        #[allow(unused_imports)]
        pub(crate) use std::sync::Arc;
        #[allow(unused_imports)]
        pub(crate) use std::process::{Command, Stdio};
        #[allow(unused_imports)]
        pub(crate) use std::time::Duration;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_gui::render::gui_fit::Fit;
        #[allow(unused_imports)]
        pub(crate) use std::collections::HashMap;
        #[allow(unused_imports)]
        pub(crate) use rbx_dom_weak::{InstanceBuilder, WeakDom};
        #[allow(unused_imports)]
        pub(crate) use std::path::{Path, PathBuf};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::chrome::Timing;
        #[allow(unused_imports)]
        pub(crate) use rbx_dom_weak::types::{UDim, UDim2, Variant};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_base::output::plain_path as plain;
    }
    #[cfg(test)]
    pub mod recorded_mesh_sort_tests {
        #[cfg(test)]
        pub use r_object_test_kit::render::recorded_mesh_sort_tests::in_test_kit;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_test_kit::render::recorded_mesh_sort_tests::in_test_kit::squares;
    }
    #[cfg(test)]
    pub use r_object_test_kit::render::recorded_pictures;
    #[cfg(test)]
    pub use r_object_test_kit::render::recorded_scenes;
    pub mod residency {
        #[cfg(test)]
        pub use r_object_render::render::residency::*;
        #[cfg(test)]
        mod tests;
        #[allow(unused_imports)]
        pub(crate) use std::sync::Arc;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::resources::GpuTexture;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_render::render::Renderer;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_effects::render::residency::in_effects::Report;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::Scene;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::in_scene::ViewRequest;
        #[allow(unused_imports)]
        pub(crate) use anyhow::anyhow;
    }
    pub mod reuse {
        #[cfg(test)]
        pub use r_object_draw::render::reuse::*;
        #[cfg(test)]
        mod tests;
    }
    pub mod shader_dir {
        #[cfg(test)]
        pub use r_object_draw::render::shader_dir::*;
        #[cfg(test)]
        mod tests;
        #[allow(unused_imports)]
        pub(crate) use std::path::Path;
    }
    pub mod skinning {
        #[cfg(test)]
        pub use r_object_effects::render::skinning::*;
        #[cfg(test)]
        pub use r_object_render::render::skinning::in_render;
        #[cfg(test)]
        mod tests;
        pub(crate) use r_object_render::render::Renderer;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::resources::StampProof;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::geometry::Vertex;
    }
    pub mod texels {
        #[cfg(test)]
        pub use r_object_draw::render::texels::*;
        #[cfg(test)]
        pub use r_object_render::render::texels::in_render;
        #[cfg(test)]
        mod tests;
    }
    pub mod texture_files {
        #[cfg(test)]
        pub use r_object_effects::render::texture_files::*;
        #[cfg(test)]
        pub use r_object_render::render::texture_files::in_render;
        #[cfg(test)]
        mod tests;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::gpu::Gpu;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::resources::GpuTexture;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::texels::{HEADER, TextureUse, header, layout};
        #[allow(unused_imports)]
        pub(crate) use anyhow::Result;
    }
    #[cfg(test)]
    pub mod tint_mask_tests {
        #[cfg(test)]
        pub use r_object_test_kit::render::tint_mask_tests::in_test_kit;
    }
    pub mod trails {
        #[cfg(test)]
        pub use r_object_effects::render::trails::*;
        #[cfg(test)]
        pub use r_object_render::render::trails::in_render;
    }
    #[cfg(test)]
    pub use r_object_test_kit::render::vertex_colour_tests;
    #[cfg(test)]
    pub mod vfx_docs_tests {
        #[cfg(test)]
        pub use r_object_test_kit::render::vfx_docs_tests::in_test_kit;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_test_kit::render::vfx_docs_tests::in_test_kit::constant;
    }
    pub mod voxel_field {
        #[cfg(test)]
        pub use r_object_light::render::voxel_field::*;
        #[cfg(test)]
        mod tests;
        #[allow(unused_imports)]
        pub(crate) use glam::{IVec3, Vec3};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_light::render::lightgrid::LocalFillers;
    }
    #[allow(unused_imports)]
    pub(crate) use std::sync::Arc;
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::render::camera::CameraSpec;
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_draw::render::resources::GpuTexture;
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_draw::render::pipelines::{HDR_FORMAT, Key};
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_draw::render::in_draw::{InstanceData, MaterialBinding, MaterialKey, ShadowLight, content_key, half};
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_draw::render::texels::TextureUse;
    #[allow(unused_imports)]
    pub(crate) use glam::Vec3;
    #[allow(unused_imports)]
    pub(crate) use anyhow::anyhow;
}
pub mod scene {
    #[cfg(test)]
    pub use r_object_scene::scene::*;
    pub mod chrome {
        #[cfg(test)]
        pub use r_object_scene::scene::chrome::*;
        #[cfg(test)]
        pub use r_object_playback::scene::chrome::in_playback;
        pub use r_object_playback::scene::chrome::in_playback::read;
    }
    pub mod extract {
        #[cfg(test)]
        pub use r_object_extract::scene::extract::*;
    }
    pub mod guis {
        #[cfg(test)]
        pub use r_object_extract::scene::guis::*;
    }
    pub mod legacy {
        #[cfg(test)]
        pub use r_object_extract::scene::legacy::*;
    }
    #[cfg(test)]
    pub use r_object_extract::scene::live;
    pub mod playback {
        #[cfg(test)]
        pub use r_object_playback::scene::playback::*;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_playback::scene::playback::live::{Changes, LiveState};
    }
    pub mod terrain {
        #[cfg(test)]
        pub use r_object_scene::scene::terrain::*;
        #[cfg(test)]
        pub use r_object_playback::scene::terrain::live;
    }
    #[cfg(test)]
    pub use r_object_extract::scene::typed_delta;
    pub use r_object_playback::scene::playback::Playback;
}
#[cfg(test)]
pub use r_object_base::script;
pub mod service {
    #[cfg(test)]
    pub use r_object_base::service::http;
    #[cfg(test)]
    pub use r_object_base::service::in_base;
    #[cfg(test)]
    pub use r_object_draw::service::in_draw;
    #[cfg(test)]
    pub use r_object_base::service::token;
}
#[cfg(test)]
pub use r_object_base::testing;
pub mod video {
    #[cfg(test)]
    pub use r_object_video::video::*;
    #[cfg(test)]
    mod tests;
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::render::camera::CameraSpec;
    #[allow(unused_imports)]
    pub(crate) use std::process::Command;
    #[allow(unused_imports)]
    pub(crate) use std::path::Path;
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_render::render::Renderer;
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::scene::Scene;
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_video::job::SceneCache;
    #[allow(unused_imports)]
    pub(crate) use glam::Vec3;
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::render::in_scene::ViewRequest;
    #[allow(unused_imports)]
    pub(crate) use crate::{output, scene};
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_render::video::in_render::robust_box;
}
#[cfg(test)]
pub use r_object_video::viewport;
#[cfg(r_object_x264)]
#[cfg(test)]
pub use r_object_base::x264;
#[cfg(test)]
#[allow(unused_imports)]
pub(crate) use r_object_base::in_base::{NoteSink, for_caller};

/// Marks a unit-test process before `main` (testing.rs)
#[cfg(test)]
mod unit_test_mark {
	extern "C" fn mark() {
		crate::testing::mark();
	}
	// SAFETY: each section is the platform's list of `extern "C" fn()` run before `main`; `mark` only stores to an atomic
	#[used]
	#[cfg_attr(windows, unsafe(link_section = ".CRT$XCU"))]
	#[cfg_attr(target_vendor = "apple", unsafe(link_section = "__DATA,__mod_init_func"))]
	#[cfg_attr(not(any(windows, target_vendor = "apple")), unsafe(link_section = ".init_array"))]
	static MARK: extern "C" fn() = mark;
}
