//! The crate r-object-tests-docs, a part of r-object's library. Its modules are the files beside this one, and the modules of the
//! crates below it stand here under the same paths, so `crate::a::b` in a file means what it always meant. A new module inside
//! one of these goes into its parent's file, a new one beside them goes here and, for other crates, into theirs (lib.rs: the package's).
#![cfg(test)]
#![allow(unexpected_cfgs)]

#[cfg(test)]
pub use r_object_base::apng;
#[cfg(test)]
pub use r_object_base::budget;
#[cfg(test)]
pub use r_object_base::clean;
pub mod cost {
    #[cfg(test)]
    pub use r_object_draw::cost::cull;
    #[cfg(test)]
    pub use r_object_draw::cost::in_draw;
    #[cfg(test)]
    pub use r_object_scene::cost::in_scene;
    #[cfg(test)]
    pub use r_object_draw::cost::meshes;
}
#[cfg(test)]
pub use r_object_base::in_base;
pub mod job {
    #[cfg(test)]
    pub use r_object_scene::job::in_scene;
}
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
    pub mod beams {
        #[cfg(test)]
        pub use r_object_effects::render::beams::*;
        #[cfg(test)]
        pub use r_object_render::render::beams::in_render;
    }
    #[cfg(test)]
    mod camera_docs_tests;
    pub mod composite {
        #[cfg(test)]
        pub use r_object_effects::render::composite::*;
        #[cfg(test)]
        pub use r_object_render::render::composite::in_render;
    }
    #[cfg(test)]
    mod docs_light_source_tests;
    #[cfg(test)]
    pub use r_object_test_kit::render::docs_light_tests;
    #[cfg(test)]
    mod docs_lighting_tests;
    #[cfg(test)]
    mod docs_material_tests;
    #[cfg(test)]
    pub use r_object_test_kit::render::docs_meshes_tests;
    #[cfg(test)]
    pub use r_object_test_kit::render::docs_parts_tests;
    #[cfg(test)]
    mod docs_post_tests;
    #[cfg(test)]
    mod docs_sky_tests;
    #[cfg(test)]
    mod docs_surfaces_tests;
    #[cfg(test)]
    pub use r_object_test_kit::render::documented_tests;
    pub mod environment {
        #[cfg(test)]
        pub use r_object_draw::render::environment::*;
    }
    #[cfg(test)]
    pub use r_object_test_kit::render::fixture_state;
    #[cfg(test)]
    mod gaps_tests;
    pub mod guis {
        #[cfg(test)]
        pub use r_object_effects::render::guis::*;
        #[cfg(test)]
        pub use r_object_render::render::guis::in_render;
        pub use r_object_render::render::guis::in_render::FrameGuis;
    }
    pub mod kept_shadows {
        #[cfg(test)]
        pub use r_object_effects::render::kept_shadows::*;
        #[cfg(test)]
        pub use r_object_render::render::kept_shadows::in_render;
    }
    pub mod lightgrid {
        #[cfg(test)]
        pub use r_object_light::render::lightgrid::*;
        #[cfg(test)]
        pub mod tests {
            #[cfg(test)]
            pub use r_object_test_kit::render::lightgrid::tests::in_test_kit;
        }
    }
    #[cfg(test)]
    mod particle_docs_tests;
    pub mod particles {
        #[cfg(test)]
        pub use r_object_effects::render::particles::*;
        #[cfg(test)]
        pub use r_object_render::render::particles::in_render;
    }
    #[cfg(test)]
    pub use r_object_test_kit::render::plain_frames;
    #[cfg(test)]
    mod recorded_cells;
    #[cfg(test)]
    mod recorded_cells_tests;
    #[cfg(test)]
    mod recorded_effect_cells_tests;
    #[cfg(test)]
    mod recorded_mesh_sort_tests;
    #[cfg(test)]
    pub use r_object_test_kit::render::recorded_pictures;
    #[cfg(test)]
    pub mod recorded_scenes {
        #[cfg(test)]
        pub use r_object_test_kit::render::recorded_scenes::*;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_test_kit::render::recorded_pictures::Picture;
    }
    #[cfg(test)]
    mod recorded_stray_particles_tests;
    pub mod skinning {
        #[cfg(test)]
        pub use r_object_effects::render::skinning::*;
        #[cfg(test)]
        pub use r_object_render::render::skinning::in_render;
    }
    #[cfg(test)]
    mod surface_rule_tests;
    #[cfg(test)]
    mod terrain_docs_tests;
    pub mod texels {
        #[cfg(test)]
        pub use r_object_draw::render::texels::*;
        #[cfg(test)]
        pub use r_object_render::render::texels::in_render;
    }
    pub mod texture_files {
        #[cfg(test)]
        pub use r_object_effects::render::texture_files::*;
        #[cfg(test)]
        pub use r_object_render::render::texture_files::in_render;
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
    mod vfx_docs_tests;
    #[cfg(test)]
    mod world_docs_tests;
    #[allow(unused_imports)]
    pub(crate) use glam::{Affine3A, Vec3};
    #[allow(unused_imports)]
    pub(crate) use std::sync::Arc;
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::render::camera::CameraSpec;
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_draw::render::in_draw::{SKY_RADIANCE, decal_tiling};
    #[cfg(test)]
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::scene::Scene;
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
        pub(crate) use r_object_playback::scene::playback::live::Changes;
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
    pub use r_object_playback::video::in_playback;
    #[cfg(test)]
    pub use r_object_render::video::in_render;
}
#[cfg(r_object_x264)]
#[cfg(test)]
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
