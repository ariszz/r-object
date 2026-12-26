//! The crate r-object-effects, a part of r-object's library. Its modules are the files beside this one, and the modules of the
//! crates below it stand here under the same paths, so `crate::a::b` in a file means what it always meant. A new module inside
//! one of these goes into its parent's file, a new one beside them goes here and, for other crates, into theirs (lib.rs: the package's).

pub use r_object_base::apng;
pub use r_object_base::budget;
pub use r_object_base::clean;
pub mod cost {
    pub use r_object_draw::cost::cull;
    pub use r_object_draw::cost::in_draw;
    pub use r_object_scene::cost::in_scene;
    pub use r_object_draw::cost::meshes;
}
pub use r_object_base::in_base;
pub mod job {
    pub use r_object_scene::job::in_scene;
}
pub use r_object_base::lod;
pub use r_object_base::mixer_rules;
pub use r_object_base::mp4;
pub use r_object_base::nvenc;
pub use r_object_base::output;
pub use r_object_base::par;
pub use r_object_scene::quality;
pub mod render {
    pub use r_object_light::render::ao;
    pub mod beams;
    pub use r_object_light::render::bloom;
    pub use r_object_scene::render::camera;
    #[doc(hidden)]
    pub mod chrome;
    pub use r_object_draw::render::clouds;
    pub mod composite;
    pub use r_object_draw::render::culling;
    pub mod detail {
        pub use r_object_draw::render::detail::in_draw;
        #[doc(hidden)]
        pub mod in_effects;
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::detail::in_draw::DetailMaps;
        #[allow(unused_imports)]
        pub(crate) use crate::render::materials;
    }
    pub use r_object_draw::render::downloads;
    pub mod environment {
        pub use r_object_draw::render::environment::*;
    }
    pub use r_object_draw::render::geometry;
    pub use r_object_draw::render::gpu;
    pub use r_object_draw::render::gpu_lost;
    pub use r_object_draw::render::gpu_scene;
    pub use r_object_gui::render::gui_files;
    pub use r_object_gui::render::gui_fit;
    pub use r_object_gui::render::gui_letters;
    pub mod guis;
    pub use r_object_light::render::highlights;
    pub use r_object_draw::render::ids;
    pub use r_object_base::render::in_base;
    pub use r_object_draw::render::in_draw;
    pub use r_object_light::render::in_light;
    pub use r_object_scene::render::in_scene;
    pub use r_object_light::render::indirect;
    #[doc(hidden)]
    pub mod kept_shadows;
    pub use r_object_light::render::kept_skies;
    pub use r_object_light::render::levels;
    pub use r_object_draw::render::light_box;
    pub use r_object_draw::render::light_clusters;
    pub mod lightgrid {
        pub use r_object_light::render::lightgrid::*;
    }
    pub mod live_gpu {
        #[doc(hidden)]
        pub mod in_effects;
        pub use r_object_scene::render::live_gpu::in_scene;
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::culling::{Bounds, Frustum, hollow_in};
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::in_draw::{DrawItem, InstanceData, sort_point};
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::gpu_scene::GpuScene;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::{Highlight, Part, Scene};
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::particles::ParticleEmitter;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::in_scene::ViewRequest;
        #[allow(unused_imports)]
        pub(crate) use crate::render::{particles, prepared, resources};
    }
    pub use r_object_draw::render::materials;
    pub use r_object_draw::render::megabuffer;
    pub use r_object_light::render::nv12;
    pub use r_object_draw::render::organic_noise;
    pub use r_object_draw::render::own_art;
    pub use r_object_draw::render::own_sky;
    pub mod particles;
    pub use r_object_draw::render::pipelines;
    pub use r_object_draw::render::plastic_grain;
    pub use r_object_light::render::post;
    pub use r_object_light::render::prepared;
    pub mod prewarm;
    pub use r_object_draw::render::profile;
    pub use r_object_gui::render::r_interface;
    pub use r_object_draw::render::renderdoc;
    pub mod residency {
        pub use r_object_draw::render::residency::in_draw;
        #[doc(hidden)]
        pub mod in_effects;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::camera::Camera;
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::in_draw::{DrawItem, MaterialBinding};
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::resources::GpuTexture;
        #[allow(unused_imports)]
        pub(crate) use r_object_light::render::in_light::Prepared;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::in_scene::ViewRequest;
    }
    pub use r_object_draw::render::resources;
    pub use r_object_draw::render::reuse;
    pub use r_object_draw::render::runs;
    pub use r_object_draw::render::shader_dir;
    pub use r_object_light::render::shadow_reuse;
    #[doc(hidden)]
    pub mod skinning;
    pub use r_object_draw::render::surface_atlas;
    pub use r_object_draw::render::texels;
    #[doc(hidden)]
    pub mod texture_files;
    pub use r_object_draw::render::texture_pack;
    pub mod trails;
    pub use r_object_light::render::voxel_field;
    pub use r_object_draw::render::wang_index;
    #[allow(unused_imports)]
    pub(crate) use r_object_draw::render::in_draw::{DrawItem, InstanceData, MESH_FLAT_EXTENT, MeshVariant, ShadowLight, SunCascade, SunPlace, TEX_MATERIAL, WANG_INDEX, content_key, decal_tiling, head_mesh, inner_pool, light_grid_enabled, local_snapshot_for, lod0_distinct_positions, names_local_file, pack_maps, smoothed_key, transformed_bounds, unclamped_opacity};
    #[allow(unused_imports)]
    pub(crate) use r_object_draw::render::resources::GpuMesh;
    #[allow(unused_imports)]
    pub(crate) use r_object_light::render::in_light::{LiveGrid, SKY_CUBE_TEXELS, SKY_LIGHT_TEXELS, SkyFaceImages, build_specular_chain, cube_to_halves, decode_sky_face, environment_cache_key, grid_sun_for, sky_texel_levels, stretched_texels};
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::render::in_scene::ViewRequest;
    #[allow(unused_imports)]
    pub(crate) use r_object_base::render::in_base::{distance_lod, run_test_read_hook};
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::scene::guis::in_scene::fnv1a;
}
pub mod scene {
    pub use r_object_scene::scene::*;
    pub mod extract {
        pub use r_object_scene::scene::extract::in_scene;
        pub use r_object_scene::scene::extract::mesh_type;
    }
    pub mod guis {
        pub use r_object_scene::scene::guis::in_scene;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::guis::in_scene::{GRADIENT_KEYS, Gui, GuiKind, GuiReport, ImagePlace, Laid, NAME_RISE, NameTag, Pictured, ScreenArea, Shaped, SkippedGui, TagPart, TextPanel, Viewport, ViewportKind, chrome, stamp_gui_hash, top_bar_buttons_end, top_bar_inset};
    }
    pub mod legacy {
        pub use r_object_scene::scene::legacy::in_scene;
    }
    pub mod playback {
        pub use r_object_scene::scene::playback::in_scene;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::playback::in_scene::Birth;
    }
}
pub use r_object_base::script;
pub mod service {
    pub use r_object_base::service::http;
    pub use r_object_base::service::in_base;
    pub use r_object_draw::service::in_draw;
    pub use r_object_base::service::token;
}
pub use r_object_base::testing;
#[cfg(r_object_x264)]
pub use r_object_base::x264;
#[allow(unused_imports)]
pub(crate) use r_object_base::in_base::say;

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
