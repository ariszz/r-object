//! The crate r-object-playback, a part of r-object's library. Its modules are the files beside this one, and the modules of the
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
    }
    pub mod live_gpu {
        pub use r_object_scene::render::live_gpu::in_scene;
    }
    pub mod particles {
        pub use r_object_scene::render::particles::in_scene;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::particles::in_scene::LONGEST_LIFE;
    }
    pub mod skinning {
        pub use r_object_scene::render::skinning::in_scene;
    }
    #[allow(unused_imports)]
    pub(crate) use r_object_base::render::in_base::distance_lod;
}
pub mod scene {
    pub use r_object_scene::scene::*;
    pub mod chrome {
        pub use r_object_scene::scene::chrome::*;
        #[doc(hidden)]
        pub mod in_playback;
        pub use crate::scene::chrome::in_playback::read;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::load::Document;
        #[allow(unused_imports)]
        pub(crate) use crate::scene::props;
    }
    pub mod extract {
        pub use r_object_scene::scene::extract::in_scene;
        pub use r_object_scene::scene::extract::mesh_type;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::extract::in_scene::{material_variant_name, uses_2022, walk_stops};
    }
    pub mod guis {
        pub use r_object_scene::scene::guis::in_scene;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::guis::in_scene::chrome;
    }
    pub mod legacy {
        pub use r_object_scene::scene::legacy::in_scene;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::legacy::in_scene::{SMOKE_LIFE, smoke_start};
    }
    pub mod playback;
    pub mod terrain {
        pub use r_object_scene::scene::terrain::*;
        #[doc(hidden)]
        pub mod live;
    }
    pub use crate::scene::playback::Playback;
}
pub use r_object_base::script;
pub mod service {
    pub use r_object_base::service::http;
    pub use r_object_base::service::in_base;
    pub use r_object_base::service::token;
}
pub use r_object_base::testing;
pub mod video {
    #[doc(hidden)]
    pub mod in_playback;
    #[allow(unused_imports)]
    pub(crate) use crate::video::in_playback::{CameraKey, normalize_camera_track};
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::render::camera::CameraSpec;
    #[allow(unused_imports)]
    pub(crate) use crate::scene;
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
