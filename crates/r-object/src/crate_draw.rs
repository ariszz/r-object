//! The crate r-object-draw, a part of r-object's library. Its modules are the files beside this one, and the modules of the
//! crates below it stand here under the same paths, so `crate::a::b` in a file means what it always meant. A new module inside
//! one of these goes into its parent's file, a new one beside them goes here and, for other crates, into theirs (lib.rs: the package's).
#![allow(unexpected_cfgs)]

pub use r_object_base::apng;
pub use r_object_base::budget;
pub use r_object_base::clean;
pub mod cost {
    pub mod cull;
    #[doc(hidden)]
    pub mod in_draw;
    pub use r_object_scene::cost::in_scene;
    pub mod meshes;
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::render::camera::Camera;
    #[allow(unused_imports)]
    pub(crate) use crate::cost::cull::{Culler, world_box};
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::cost::in_scene::FORCEFIELD;
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::scene::{Geometry, Part};
    #[allow(unused_imports)]
    pub(crate) use crate::cost::meshes::Meshes;
    #[allow(unused_imports)]
    pub(crate) use crate::scene::extract::mesh_type;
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
    pub mod beams {
        #[doc(hidden)]
        pub mod in_draw;
    }
    pub use r_object_scene::render::camera;
    pub mod clouds;
    pub mod composite {
        #[doc(hidden)]
        pub mod in_draw;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::character::Composite;
        #[allow(unused_imports)]
        pub(crate) use crate::render::composite::in_draw::{KEY_PREFIX, has_local_file, stamped_key_checked};
    }
    #[doc(hidden)]
    pub mod culling;
    pub mod detail {
        #[doc(hidden)]
        pub mod in_draw;
    }
    #[doc(hidden)]
    pub mod downloads;
    pub mod environment;
    pub mod geometry;
    pub mod gpu;
    pub mod gpu_lost;
    pub mod gpu_scene;
    #[doc(hidden)]
    pub mod ids;
    pub use r_object_base::render::in_base;
    #[doc(hidden)]
    pub mod in_draw;
    pub use r_object_scene::render::in_scene;
    #[doc(hidden)]
    pub mod light_box;
    #[doc(hidden)]
    pub mod light_clusters;
    pub mod lightgrid {
        pub use r_object_scene::render::lightgrid::in_scene;
    }
    pub mod live_gpu {
        pub use r_object_scene::render::live_gpu::in_scene;
    }
    pub mod materials;
    #[doc(hidden)]
    pub mod megabuffer;
    #[doc(hidden)]
    pub mod organic_noise;
    #[doc(hidden)]
    pub mod own_art;
    #[doc(hidden)]
    pub mod own_sky;
    pub mod particles {
        #[doc(hidden)]
        pub mod in_draw;
        pub use r_object_scene::render::particles::in_scene;
    }
    #[doc(hidden)]
    pub mod pipelines;
    #[doc(hidden)]
    pub mod plastic_grain;
    #[doc(hidden)]
    pub mod profile;
    #[doc(hidden)]
    pub mod renderdoc;
    pub mod residency {
        #[doc(hidden)]
        pub mod in_draw;
        #[allow(unused_imports)]
        pub(crate) use crate::render::residency::in_draw::{give_back_id, take_id};
    }
    pub mod resources;
    #[doc(hidden)]
    pub mod reuse;
    #[doc(hidden)]
    pub mod runs;
    pub mod shader_dir;
    pub mod skinning {
        #[doc(hidden)]
        pub mod in_draw;
        pub use r_object_scene::render::skinning::in_scene;
        #[allow(unused_imports)]
        pub(crate) use crate::render::skinning::in_draw::VertexBufferPool;
    }
    #[doc(hidden)]
    pub mod surface_atlas;
    #[doc(hidden)]
    pub mod texels;
    pub mod texture_files {
        #[doc(hidden)]
        pub mod in_draw;
        #[allow(unused_imports)]
        pub(crate) use crate::render::gpu::Gpu;
        #[allow(unused_imports)]
        pub(crate) use crate::render::texels::{HEADER, layout};
        #[allow(unused_imports)]
        pub(crate) use crate::render::texture_files::in_draw::Source;
    }
    pub mod texture_pack;
    #[doc(hidden)]
    pub mod wang_index;
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::render::camera::CameraSpec;
    #[allow(unused_imports)]
    pub(crate) use crate::render::in_draw::{DrawItem, InstanceData, MaterialBinding, SKY_RADIANCE, content_key_checked, half, names_local_file, view_focus};
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::scene::{Geometry, Part};
    #[allow(unused_imports)]
    pub(crate) use crate::render::resources::{GpuMesh, GpuTexture};
    #[allow(unused_imports)]
    pub(crate) use r_object_base::render::in_base::INNER_POOL;
    #[allow(unused_imports)]
    pub(crate) use crate::render::pipelines::Key;
    #[allow(unused_imports)]
    pub(crate) use crate::render::materials::MaterialParams;
    #[allow(unused_imports)]
    pub(crate) use crate::render::texture_pack::TexturePack;
    #[allow(unused_imports)]
    pub(crate) use crate::render::texels::TextureUse;
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::render::in_scene::ViewRequest;
    #[allow(unused_imports)]
    pub(crate) use anyhow::anyhow;
}
pub use r_object_scene::scene;
pub use r_object_base::script;
pub mod service {
    pub use r_object_base::service::http;
    pub use r_object_base::service::in_base;
    #[doc(hidden)]
    pub mod in_draw;
    pub use r_object_base::service::token;
    #[allow(unused_imports)]
    pub(crate) use crate::service::in_draw::{RememberedGpu, remember_discrete_gpu, remembered_gpu, write_remembered_gpu};
    #[allow(unused_imports)]
    pub(crate) use crate::output;
}
pub use r_object_base::testing;
#[cfg(r_object_x264)]
pub use r_object_base::x264;
#[allow(unused_imports)]
pub(crate) use r_object_base::in_base::worker_threads;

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
