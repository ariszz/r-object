//! The crate r-object-base, a part of r-object's library. Its modules are the files beside this one, and the modules of the
//! crates below it stand here under the same paths, so `crate::a::b` in a file means what it always meant. A new module inside
//! one of these goes into its parent's file, a new one beside them goes here and, for other crates, into theirs (lib.rs: the package's).

#[doc(hidden)]
pub mod apng;
pub mod budget;
pub mod clean;
#[doc(hidden)]
pub mod in_base;
pub mod lod;
#[doc(hidden)]
pub mod mixer_rules;
pub mod mp4;
pub mod nvenc;
pub mod output;
#[doc(hidden)]
pub mod par;
pub mod render {
    #[doc(hidden)]
    pub mod in_base;
    #[allow(unused_imports)]
    pub(crate) use crate::render::in_base::inner_pool_if_started;
}
pub mod script;
pub mod service {
    pub mod http;
    #[doc(hidden)]
    pub mod in_base;
    pub mod token;
    #[allow(unused_imports)]
    pub(crate) use crate::service::in_base::GENERATION;
}
#[doc(hidden)]
pub mod testing;
#[cfg(r_object_x264)]
pub mod x264;
#[allow(unused_imports)]
pub(crate) use crate::in_base::{Caller, DEFAULT_MEMORY_FLOOR, MEMORY_ADVICE, available_memory, caller_gone, for_caller, gigabytes_text, memory_cap, memory_floor, memory_wait, process_commit, process_resident, say, setting, total_memory, wait_for_memory, worker_threads};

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
