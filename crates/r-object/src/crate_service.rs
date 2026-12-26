//! The crate r-object-service, a part of r-object's library. Its modules are the files beside this one, and the modules of the
//! crates below it stand here under the same paths, so `crate::a::b` in a file means what it always meant. A new module inside
//! one of these goes into its parent's file, a new one beside them goes here and, for other crates, into theirs (lib.rs: the package's).
#![allow(unexpected_cfgs)]

pub use r_object_base::apng;
pub use r_object_video::audio;
pub use r_object_base::budget;
pub use r_object_base::clean;
pub mod cost {
    pub use r_object_draw::cost::cull;
    pub use r_object_draw::cost::in_draw;
    #[cfg(test)]
    pub use r_object_scene::cost::in_scene;
    pub use r_object_draw::cost::meshes;
}
pub use r_object_base::in_base;
pub mod job {
    pub use r_object_video::job::*;
}
pub use r_object_video::lint;
pub use r_object_base::lod;
pub use r_object_base::mixer_rules;
pub use r_object_base::mp4;
pub use r_object_base::nvenc;
pub use r_object_base::output;
pub use r_object_base::par;
#[cfg(test)]
pub use r_object_scene::quality;
pub mod render {
    pub use r_object_render::render::*;
    pub mod beams {
        pub use r_object_draw::render::beams::in_draw;
        pub use r_object_render::render::beams::in_render;
    }
    pub mod composite {
        pub use r_object_draw::render::composite::in_draw;
        pub use r_object_render::render::composite::in_render;
    }
    pub mod environment {
        pub use r_object_draw::render::environment::*;
    }
    pub mod guis {
        pub use r_object_render::render::guis::in_render;
        pub use r_object_render::render::guis::in_render::FrameGuis;
    }
    pub mod kept_shadows {
        pub use r_object_render::render::kept_shadows::in_render;
    }
    pub mod lightgrid {
        #[cfg(test)]
        pub use r_object_scene::render::lightgrid::in_scene;
    }
    pub mod particles {
        pub use r_object_draw::render::particles::in_draw;
        pub use r_object_render::render::particles::in_render;
        #[cfg(test)]
        pub use r_object_scene::render::particles::in_scene;
    }
    pub mod skinning {
        pub use r_object_draw::render::skinning::in_draw;
        pub use r_object_render::render::skinning::in_render;
        #[cfg(test)]
        pub use r_object_scene::render::skinning::in_scene;
    }
    pub mod texels {
        pub use r_object_draw::render::texels::*;
        pub use r_object_render::render::texels::in_render;
    }
    pub mod texture_files {
        pub use r_object_draw::render::texture_files::in_draw;
        pub use r_object_render::render::texture_files::in_render;
    }
    pub mod trails {
        pub use r_object_render::render::trails::in_render;
    }
}
#[cfg(test)]
pub use r_object_scene::scene;
pub use r_object_base::script;
pub mod service;
pub use r_object_base::testing;
pub mod video {
    pub use r_object_video::video::*;
}
pub use r_object_video::viewport;
#[cfg(r_object_x264)]
pub use r_object_base::x264;
#[allow(unused_imports)]
pub(crate) use r_object_base::in_base::{CALLER_SETTINGS, Caller, available_memory, for_caller, process_commit, release_free_memory, say, worker_threads};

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
