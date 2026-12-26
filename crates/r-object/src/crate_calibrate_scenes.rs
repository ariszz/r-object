//! The crate r-object-calibrate-scenes, a part of r-object's library. Its modules are the files beside this one, and the modules of the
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
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::environment::in_scene::{moon_direction, sun_direction};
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
    pub mod extract {
        pub use r_object_scene::scene::extract::in_scene;
        pub use r_object_scene::scene::extract::mesh_type;
    }
    pub mod guis {
        pub use r_object_scene::scene::guis::in_scene;
    }
    pub mod legacy {
        pub use r_object_scene::scene::legacy::in_scene;
    }
    pub mod playback {
        pub use r_object_playback::scene::playback::*;
    }
    pub mod terrain {
        pub use r_object_scene::scene::terrain::*;
        pub use r_object_playback::scene::terrain::live;
    }
    pub use r_object_playback::scene::playback::Playback;
}
pub use r_object_base::script;
pub mod service {
    pub use r_object_base::service::http;
    pub use r_object_base::service::in_base;
    pub use r_object_base::service::token;
}
pub mod studio {
    #[cfg(windows)]
    pub mod calibrate {
        pub mod attacks {
            #[doc(hidden)]
            pub mod in_calibrate_scenes;
            #[allow(unused_imports)]
            pub(crate) use crate::studio::calibrate::attacks::in_calibrate_scenes::find;
        }
        #[doc(hidden)]
        pub mod characters;
        #[doc(hidden)]
        pub mod environment;
        pub mod geometry {
            #[doc(hidden)]
            pub mod in_calibrate_scenes;
            #[allow(unused_imports)]
            pub(crate) use r_object_scene::scene::build::ModelBuilder;
            #[allow(unused_imports)]
            pub(crate) use crate::studio::calibrate::geometry::in_calibrate_scenes::folder_root;
        }
        #[doc(hidden)]
        pub mod in_calibrate_scenes;
        #[doc(hidden)]
        pub mod lights;
        #[doc(hidden)]
        pub mod particles;
        pub mod timeline;
        #[allow(unused_imports)]
        pub(crate) use crate::studio::calibrate::in_calibrate_scenes::{BeamProperties, Experiment, HEAD, Probe, QUAD_MESH, Run, SKY_DARK, SKY_WHITE, add_beam, dark, flat_ambient, quad_cframe, set_mesh, sun_only};
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::camera::CameraSpec;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::environment::Environment;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::build::{ModelBuilder, PartSpec};
        #[allow(unused_imports)]
        pub(crate) use anyhow::bail;
        #[allow(unused_imports)]
        pub(crate) use crate::scene;
    }
    pub mod compare {
        #[doc(hidden)]
        pub mod in_calibrate_scenes;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::in_scene::ViewRequest;
        #[allow(unused_imports)]
        pub(crate) use crate::studio::compare::in_calibrate_scenes::compared_view;
    }
    #[allow(unused_imports)]
    pub(crate) use anyhow::bail;
}
pub use r_object_base::testing;
pub mod video {
    pub use r_object_playback::video::in_playback;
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
