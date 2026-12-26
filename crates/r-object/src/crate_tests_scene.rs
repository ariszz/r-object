//! The crate r-object-tests-scene, a part of r-object's library. Its modules are the files beside this one, and the modules of the
//! crates below it stand here under the same paths, so `crate::a::b` in a file means what it always meant. A new module inside
//! one of these goes into its parent's file, a new one beside them goes here and, for other crates, into theirs (lib.rs: the package's).
#![cfg(test)]
#![allow(unexpected_cfgs)]

#[cfg(test)]
pub use r_object_base::apng;
#[cfg(test)]
pub use r_object_video::audio;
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
    pub use r_object_video::job::*;
}
#[cfg(test)]
pub use r_object_video::lint;
#[cfg(test)]
pub use r_object_base::lod;
#[cfg(test)]
pub use r_object_base::mixer_rules;
pub mod mp4 {
    #[cfg(test)]
    pub use r_object_base::mp4::*;
    #[cfg(test)]
    mod tests;
}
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
    pub mod chrome {
        #[cfg(test)]
        pub use r_object_effects::render::chrome::*;
        #[cfg(test)]
        mod tests;
        #[allow(unused_imports)]
        pub(crate) use std::sync::Arc;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::guis::in_scene::Gui;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_effects::render::guis::{GuiKey, Members};
        #[allow(unused_imports)]
        pub(crate) use std::collections::HashSet;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::chrome::Timing;
    }
    pub mod composite {
        #[cfg(test)]
        pub use r_object_effects::render::composite::*;
        #[cfg(test)]
        pub use r_object_render::render::composite::in_render;
    }
    pub mod environment {
        #[cfg(test)]
        pub use r_object_draw::render::environment::*;
    }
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
    }
    pub mod particles {
        #[cfg(test)]
        pub use r_object_effects::render::particles::*;
        #[cfg(test)]
        pub use r_object_render::render::particles::in_render;
    }
    pub mod skinning {
        #[cfg(test)]
        pub use r_object_effects::render::skinning::*;
        #[cfg(test)]
        pub use r_object_render::render::skinning::in_render;
    }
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
    pub mod trails {
        #[cfg(test)]
        pub use r_object_effects::render::trails::*;
        #[cfg(test)]
        pub use r_object_render::render::trails::in_render;
    }
}
pub mod scene {
    #[cfg(test)]
    pub use r_object_scene::scene::*;
    pub mod adornments {
        #[cfg(test)]
        pub use r_object_scene::scene::adornments::*;
        #[cfg(test)]
        mod tests;
    }
    pub mod bones {
        #[cfg(test)]
        pub use r_object_scene::scene::bones::*;
        #[cfg(test)]
        mod tests;
    }
    pub mod chrome {
        #[cfg(test)]
        pub use r_object_scene::scene::chrome::*;
        #[cfg(test)]
        pub use r_object_playback::scene::chrome::in_playback;
        #[cfg(test)]
        pub(crate) mod tests;
        pub use r_object_playback::scene::chrome::in_playback::read;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::load::Document;
        #[allow(unused_imports)]
        pub(crate) use rbx_dom_weak::types::Variant;
        #[allow(unused_imports)]
        pub(crate) use crate::scene::props;
    }
    pub mod collision {
        #[cfg(test)]
        pub use r_object_scene::scene::collision::*;
        #[cfg(test)]
        mod tests;
        #[allow(unused_imports)]
        pub(crate) use std::sync::Arc;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::{Geometry, Part, Scene};
        #[allow(unused_imports)]
        pub(crate) use rbx_dom_weak::types::SharedString;
        #[allow(unused_imports)]
        pub(crate) use glam::Vec3;
    }
    pub mod constraints {
        #[cfg(test)]
        pub use r_object_scene::scene::constraints::*;
        #[cfg(test)]
        mod tests;
    }
    #[cfg(test)]
    mod docs_light_tests;
    #[cfg(test)]
    mod documented_tests;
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
    pub mod live {
        #[cfg(test)]
        pub use r_object_extract::scene::live::*;
        #[cfg(test)]
        mod terrain_tests;
        #[cfg(test)]
        mod tests;
    }
    pub mod load {
        #[cfg(test)]
        pub use r_object_scene::scene::load::*;
        #[cfg(test)]
        mod tests;
    }
    pub mod playback {
        #[cfg(test)]
        pub use r_object_playback::scene::playback::*;
        #[doc(hidden)]
        pub mod in_tests_scene;
        pub mod live {
            #[cfg(test)]
            pub use r_object_playback::scene::playback::live::*;
            #[cfg(test)]
            mod zoom_tests;
            #[cfg(test)]
            #[allow(unused_imports)]
            pub(crate) use r_object_scene::scene::load::Document;
            #[cfg(test)]
            #[allow(unused_imports)]
            pub(crate) use r_object_playback::scene::playback::{Paths, Playback, StateEvents};
            #[allow(unused_imports)]
            pub(crate) use rbx_dom_weak::types::Variant;
        }
        #[cfg(test)]
        mod moments;
        #[cfg(test)]
        mod tests;
        pub(crate) use crate::scene::playback::in_tests_scene::drawn_scene;
        #[allow(unused_imports)]
        pub(crate) use glam::{Affine3A, Quat, Vec3};
        #[allow(unused_imports)]
        pub(crate) use std::collections::BTreeMap;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_playback::scene::playback::live::{Changes, LiveState};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::load::Document;
        #[allow(unused_imports)]
        pub(crate) use rbx_dom_weak::types::{Ref, Variant};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::Scene;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::trails::TrailPoint;
        #[allow(unused_imports)]
        pub(crate) use crate::scene::props;
    }
    pub mod session {
        #[cfg(test)]
        pub use r_object_compare::scene::session::*;
        #[cfg(test)]
        mod tests;
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::in_scene::Background;
        #[allow(unused_imports)]
        pub(crate) use rbx_dom_weak::{InstanceBuilder, WeakDom};
        #[cfg(test)]
        #[allow(unused_imports)]
        pub(crate) use r_object_render::render::Renderer;
        #[allow(unused_imports)]
        pub(crate) use serde_json::{Value, json};
        #[allow(unused_imports)]
        pub(crate) use crate::scene::{extract, load};
        #[allow(unused_imports)]
        pub(crate) use crate::{job, output};
    }
    pub mod terrain {
        #[cfg(test)]
        pub use r_object_scene::scene::terrain::*;
        #[cfg(test)]
        pub use r_object_playback::scene::terrain::live;
        #[cfg(test)]
        pub(super) mod tests;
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
pub use r_object_compare::studio;
#[cfg(test)]
pub use r_object_base::testing;
pub mod video {
    #[cfg(test)]
    pub use r_object_video::video::*;
}
#[cfg(test)]
pub use r_object_video::viewport;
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
