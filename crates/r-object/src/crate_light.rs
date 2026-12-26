//! The crate r-object-light, a part of r-object's library. Its modules are the files beside this one, and the modules of the
//! crates below it stand here under the same paths, so `crate::a::b` in a file means what it always meant. A new module inside
//! one of these goes into its parent's file, a new one beside them goes here and, for other crates, into theirs (lib.rs: the package's).
#![allow(unexpected_cfgs)]

pub use r_object_base::apng;
pub use r_object_base::budget;
pub use r_object_base::clean;
pub mod cost {
    pub use r_object_draw::cost::cull;
    pub use r_object_draw::cost::in_draw;
    pub use r_object_scene::cost::in_scene;
    pub use r_object_draw::cost::meshes;
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::cost::in_scene::FORCEFIELD;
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
    #[doc(hidden)]
    pub mod ao;
    pub mod beams {
        pub use r_object_draw::render::beams::in_draw;
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::beams::in_draw::BeamVertex;
    }
    #[doc(hidden)]
    pub mod bloom;
    pub use r_object_scene::render::camera;
    pub use r_object_draw::render::clouds;
    pub mod composite {
        pub use r_object_draw::render::composite::in_draw;
    }
    pub use r_object_draw::render::culling;
    pub mod detail {
        pub use r_object_draw::render::detail::in_draw;
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::detail::in_draw::DetailMaps;
    }
    pub use r_object_draw::render::downloads;
    pub mod environment {
        pub use r_object_draw::render::environment::*;
    }
    pub use r_object_draw::render::geometry;
    pub use r_object_draw::render::gpu;
    pub use r_object_draw::render::gpu_lost;
    pub use r_object_draw::render::gpu_scene;
    #[doc(hidden)]
    pub mod highlights;
    pub use r_object_draw::render::ids;
    pub use r_object_base::render::in_base;
    pub use r_object_draw::render::in_draw;
    #[doc(hidden)]
    pub mod in_light;
    pub use r_object_scene::render::in_scene;
    #[doc(hidden)]
    pub mod indirect;
    #[doc(hidden)]
    pub mod kept_skies;
    #[doc(hidden)]
    pub mod levels;
    pub use r_object_draw::render::light_box;
    pub use r_object_draw::render::light_clusters;
    pub mod lightgrid;
    pub mod live_gpu {
        pub use r_object_scene::render::live_gpu::in_scene;
    }
    pub use r_object_draw::render::materials;
    pub use r_object_draw::render::megabuffer;
    #[doc(hidden)]
    pub mod nv12;
    pub use r_object_draw::render::organic_noise;
    pub use r_object_draw::render::own_art;
    pub use r_object_draw::render::own_sky;
    pub mod particles {
        pub use r_object_draw::render::particles::in_draw;
        #[doc(hidden)]
        pub mod in_light;
        pub use r_object_scene::render::particles::in_scene;
        #[allow(unused_imports)]
        pub(crate) use crate::render::particles::in_light::{ParticleGroup, PreparedParticles};
        #[allow(unused_imports)]
        pub(crate) use r_object_draw::render::particles::in_draw::ParticleVertex;
    }
    pub use r_object_draw::render::pipelines;
    pub use r_object_draw::render::plastic_grain;
    #[doc(hidden)]
    pub mod post;
    #[doc(hidden)]
    pub mod prepared;
    pub use r_object_draw::render::profile;
    pub use r_object_draw::render::renderdoc;
    pub mod residency {
        pub use r_object_draw::render::residency::in_draw;
    }
    pub use r_object_draw::render::resources;
    pub use r_object_draw::render::reuse;
    pub use r_object_draw::render::runs;
    pub use r_object_draw::render::shader_dir;
    #[doc(hidden)]
    pub mod shadow_reuse;
    pub mod skinning {
        pub use r_object_draw::render::skinning::in_draw;
        pub use r_object_scene::render::skinning::in_scene;
    }
    pub use r_object_draw::render::surface_atlas;
    pub use r_object_draw::render::texels;
    pub mod texture_files {
        pub use r_object_draw::render::texture_files::in_draw;
    }
    pub use r_object_draw::render::texture_pack;
    #[doc(hidden)]
    pub mod voxel_field;
    pub use r_object_draw::render::wang_index;
    #[allow(unused_imports)]
    pub(crate) use r_object_draw::render::environment::CubeImage;
    #[allow(unused_imports)]
    pub(crate) use r_object_draw::render::in_draw::{DrawFamilies, DrawItem, InstanceData, LOCAL_LIGHT_FAR_START, SKY_RADIANCE, ShadowLight, SunCascade, SunPlace, content_key, content_key_checked, half, names_local_file};
    #[allow(unused_imports)]
    pub(crate) use r_object_draw::render::resources::{GpuTexture, Weighed};
    #[allow(unused_imports)]
    pub(crate) use crate::render::in_light::{Prepared, SpecularChain, filtered_chain};
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::scene::Scene;
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::render::in_scene::ViewRequest;
    #[allow(unused_imports)]
    pub(crate) use anyhow::anyhow;
    #[allow(unused_imports)]
    pub(crate) use r_object_base::render::in_base::run_test_read_hook;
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
        pub(crate) use r_object_scene::scene::guis::in_scene::GuiKind;
    }
    pub mod legacy {
        pub use r_object_scene::scene::legacy::in_scene;
    }
    pub mod playback {
        pub use r_object_scene::scene::playback::in_scene;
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
