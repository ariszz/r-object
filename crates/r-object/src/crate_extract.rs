//! The crate r-object-extract, a part of r-object's library. Its modules are the files beside this one, and the modules of the
//! crates below it stand here under the same paths, so `crate::a::b` in a file means what it always meant. A new module inside
//! one of these goes into its parent's file, a new one beside them goes here and, for other crates, into theirs (lib.rs: the package's).
#![allow(unexpected_cfgs)]

pub use r_object_base::apng;
pub use r_object_base::budget;
pub use r_object_base::clean;
pub mod cost {
    pub use r_object_scene::cost::in_scene;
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
    pub use r_object_scene::render::camera;
    pub mod environment {
        pub use r_object_scene::render::environment::in_scene;
    }
    pub use r_object_base::render::in_base;
    pub use r_object_scene::render::in_scene;
    pub mod lightgrid {
        pub use r_object_scene::render::lightgrid::in_scene;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::lightgrid::in_scene::{is_filler, is_local_filler};
    }
    pub mod live_gpu {
        pub use r_object_scene::render::live_gpu::in_scene;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::live_gpu::in_scene::{PartDiff, classify_part_diff, part_lightgrid_same, part_local_filler_same};
    }
    pub mod particles {
        pub use r_object_scene::render::particles::in_scene;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::particles::in_scene::PARTICLE_RADIANCE;
    }
    pub mod skinning {
        pub use r_object_scene::render::skinning::in_scene;
    }
}
pub mod scene {
    pub use r_object_scene::scene::*;
    pub mod chrome {
        pub use r_object_scene::scene::chrome::*;
        pub use r_object_playback::scene::chrome::in_playback;
        pub use r_object_playback::scene::chrome::in_playback::read;
    }
    pub mod extract;
    pub mod guis;
    pub mod legacy;
    pub mod live;
    pub mod playback {
        pub use r_object_playback::scene::playback::*;
        #[allow(unused_imports)]
        pub(crate) use r_object_playback::scene::playback::live::{Changes, FileOverlay, LiveState};
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::playback::in_scene::skewed;
    }
    pub mod terrain {
        pub use r_object_scene::scene::terrain::*;
        pub use r_object_playback::scene::terrain::live;
        pub(crate) use r_object_playback::scene::terrain::live::LiveTerrain;
    }
    pub mod typed_delta;
    pub use r_object_playback::scene::playback::Playback;
}
pub use r_object_base::script;
pub mod service {
    pub use r_object_base::service::http;
    pub use r_object_base::service::in_base;
    pub use r_object_base::service::token;
}
pub use r_object_base::testing;
pub mod video {
    pub use r_object_playback::video::in_playback;
    #[allow(unused_imports)]
    pub(crate) use r_object_playback::video::in_playback::{CameraKey, default_camera_cframe, track_camera};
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
