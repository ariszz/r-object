//! The crate r-object-scene, a part of r-object's library. Its modules are the files beside this one, and the modules of the
//! crates below it stand here under the same paths, so `crate::a::b` in a file means what it always meant. A new module inside
//! one of these goes into its parent's file, a new one beside them goes here and, for other crates, into theirs (lib.rs: the package's).
#![allow(unexpected_cfgs)]

pub use r_object_base::apng;
pub use r_object_base::budget;
pub use r_object_base::clean;
pub mod cost {
    #[doc(hidden)]
    pub mod in_scene;
    #[allow(unused_imports)]
    pub(crate) use crate::cost::in_scene::FORCEFIELD;
}
pub use r_object_base::in_base;
pub mod job {
    #[doc(hidden)]
    pub mod in_scene;
    #[allow(unused_imports)]
    pub(crate) use crate::render::in_scene::{Background, ViewRequest};
    #[allow(unused_imports)]
    pub(crate) use crate::render::camera::CameraSpec;
    #[allow(unused_imports)]
    pub(crate) use anyhow::bail;
}
pub use r_object_base::lod;
pub use r_object_base::mixer_rules;
pub use r_object_base::mp4;
pub use r_object_base::nvenc;
pub use r_object_base::output;
pub use r_object_base::par;
pub mod quality;
pub mod render {
    pub mod camera;
    pub mod environment {
        #[doc(hidden)]
        pub mod in_scene;
    }
    pub use r_object_base::render::in_base;
    #[doc(hidden)]
    pub mod in_scene;
    pub mod lightgrid {
        #[doc(hidden)]
        pub mod in_scene;
        #[allow(unused_imports)]
        pub(crate) use crate::scene::{Geometry, Part};
        #[allow(unused_imports)]
        pub(crate) use crate::scene::extract::mesh_type;
    }
    pub mod live_gpu {
        #[doc(hidden)]
        pub mod in_scene;
        #[allow(unused_imports)]
        pub(crate) use crate::scene::Part;
    }
    pub mod particles {
        #[doc(hidden)]
        pub mod in_scene;
        #[allow(unused_imports)]
        pub(crate) use crate::render::particles::in_scene::{NORMALS, emission_normal};
    }
    pub mod skinning {
        #[doc(hidden)]
        pub mod in_scene;
    }
    #[allow(unused_imports)]
    pub(crate) use crate::render::camera::CameraSpec;
    #[allow(unused_imports)]
    pub(crate) use crate::render::in_scene::SUN_SHADOWS;
}
pub mod scene;
pub use r_object_base::script;
pub mod service {
    pub use r_object_base::service::http;
    pub use r_object_base::service::in_base;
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
