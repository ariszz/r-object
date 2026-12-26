//! The crate r-object-test-kit, a part of r-object's library. Its modules are the files beside this one, and the modules of the
//! crates below it stand here under the same paths, so `crate::a::b` in a file means what it always meant. A new module inside
//! one of these goes into its parent's file, a new one beside them goes here and, for other crates, into theirs (lib.rs: the package's).
#![allow(dead_code, unused_imports, unexpected_cfgs)]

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
    pub use r_object_render::render::*;
    pub mod beams {
        pub use r_object_effects::render::beams::*;
        pub use r_object_render::render::beams::in_render;
    }
    pub mod composite {
        pub use r_object_effects::render::composite::*;
        pub use r_object_render::render::composite::in_render;
    }
    #[doc(hidden)]
    pub mod docs_light_tests;
    #[doc(hidden)]
    pub mod docs_meshes_tests;
    #[doc(hidden)]
    pub mod docs_parts_tests;
    #[doc(hidden)]
    pub mod documented_tests;
    pub mod environment {
        pub use r_object_draw::render::environment::*;
    }
    #[doc(hidden)]
    pub mod fixture_state;
    pub mod guis {
        pub use r_object_effects::render::guis::*;
        pub use r_object_render::render::guis::in_render;
        pub use r_object_render::render::guis::in_render::FrameGuis;
    }
    pub mod kept_shadows {
        pub use r_object_effects::render::kept_shadows::*;
        pub use r_object_render::render::kept_shadows::in_render;
    }
    pub mod lightgrid {
        pub use r_object_light::render::lightgrid::*;
        pub mod tests {
            #[doc(hidden)]
            pub mod in_test_kit;
            #[allow(unused_imports)]
            pub(crate) use r_object_scene::scene::{Geometry, Part};
            #[allow(unused_imports)]
            pub(crate) use glam::Vec3;
        }
    }
    pub mod particles {
        pub use r_object_effects::render::particles::*;
        pub use r_object_render::render::particles::in_render;
    }
    #[doc(hidden)]
    pub mod plain_frames;
    pub mod recorded_mesh_sort_tests {
        #[doc(hidden)]
        pub mod in_test_kit;
        #[allow(unused_imports)]
        pub(crate) use glam::Vec3;
    }
    #[doc(hidden)]
    pub mod recorded_pictures;
    #[doc(hidden)]
    pub mod recorded_scenes;
    pub mod skinning {
        pub use r_object_effects::render::skinning::*;
        pub use r_object_render::render::skinning::in_render;
    }
    pub mod texels {
        pub use r_object_draw::render::texels::*;
        pub use r_object_render::render::texels::in_render;
    }
    pub mod texture_files {
        pub use r_object_effects::render::texture_files::*;
        pub use r_object_render::render::texture_files::in_render;
    }
    pub mod tint_mask_tests {
        #[doc(hidden)]
        pub mod in_test_kit;
        #[allow(unused_imports)]
        pub(crate) use glam::Vec3;
        #[allow(unused_imports)]
        pub(crate) use crate::render::tint_mask_tests::in_test_kit::flat_light;
    }
    pub mod trails {
        pub use r_object_effects::render::trails::*;
        pub use r_object_render::render::trails::in_render;
    }
    #[doc(hidden)]
    pub mod vertex_colour_tests;
    pub mod vfx_docs_tests {
        #[doc(hidden)]
        pub mod in_test_kit;
        #[allow(unused_imports)]
        pub(crate) use r_object_playback::scene::playback::Playback;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::Scene;
        #[allow(unused_imports)]
        pub(crate) use r_object_extract::scene::extract::extract;
        #[allow(unused_imports)]
        pub(crate) use crate::render::vfx_docs_tests::in_test_kit::play;
    }
    #[allow(unused_imports)]
    pub(crate) use glam::{Affine3A, Vec3};
    #[allow(unused_imports)]
    pub(crate) use std::sync::Arc;
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::render::camera::CameraSpec;
    #[allow(unused_imports)]
    pub(crate) use anyhow::Result;
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::scene::Scene;
    #[allow(unused_imports)]
    pub(crate) use r_object_draw::render::in_draw::{ShadowLight, SunCascade, half};
}
pub mod scene {
    pub use r_object_scene::scene::*;
    pub mod chrome {
        pub use r_object_scene::scene::chrome::*;
        pub use r_object_playback::scene::chrome::in_playback;
        pub use r_object_playback::scene::chrome::in_playback::read;
    }
    pub mod extract {
        pub use r_object_extract::scene::extract::*;
    }
    pub mod guis {
        pub use r_object_extract::scene::guis::*;
    }
    pub mod legacy {
        pub use r_object_extract::scene::legacy::*;
    }
    pub use r_object_extract::scene::live;
    pub mod playback {
        pub use r_object_playback::scene::playback::*;
    }
    pub mod terrain {
        pub use r_object_scene::scene::terrain::*;
        pub use r_object_playback::scene::terrain::live;
    }
    pub use r_object_extract::scene::typed_delta;
    pub use r_object_playback::scene::playback::Playback;
}
pub use r_object_base::script;
pub mod service {
    pub use r_object_base::service::http;
    pub use r_object_base::service::in_base;
    pub use r_object_draw::service::in_draw;
    pub use r_object_base::service::token;
}
pub use r_object_base::testing;
pub mod video {
    pub use r_object_playback::video::in_playback;
    pub use r_object_render::video::in_render;
}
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
