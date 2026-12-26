//! r-object: renders Roblox 3D objects (models, parts, meshes, characters) offline.
//!
//! - [`scene`]: a Roblox model file (or Studio export) → the scene description the renderer draws
//! - [`render`]: the wgpu renderer (shared GPU device, cached meshes and textures, headless views)
//! - [`job`]: a render request (input, views, output directory) run against a renderer
//! - [`output`]: PNG encoding and the state / output paths
//! - [`service`]: the warm render service many agents share, and its client
//! - [`studio`]: the Studio parity harness (capture Studio, compare, calibration experiments)
//! - [`clean`]: disk use (identical files linked into one, old derived images removed)
//! - [`inspect`]: what a render shows, read back as text (parts by coverage, a pixel's part, two
//!   renders compared)
//! - [`lod`]: Roblox's levels of detail and distance culling for a camera (`--lod roblox`)
//! - [`quality`]: what a Roblox client draws at each graphics quality level (`--quality`)
//! - [`lint`]: authoring lints over what a render or a video draws (weightless particles; over a
//!   video, linear fades, restraint within a form, frozen clouds, refused images, rigid beams, counts
//!   per effect)

/// The asset store a [`render::Renderer`] draws from (a program that embeds r-object makes one: `r_object_assets::Assets::new`).
pub use r_object_assets;

#[doc(hidden)]
pub use r_object_base::apng;
pub use r_object_video::audio;
pub use r_object_base::budget;
pub use r_object_base::clean;
pub mod cost {
    pub use r_object_cost::cost::*;
}
pub use r_object_cost::inspect;
pub mod job {
    pub use r_object_video::job::*;
}
pub use r_object_video::lint;
pub use r_object_base::lod;
#[doc(hidden)]
pub use r_object_base::mixer_rules;
/// The gain a placed Sound is mixed at for its distance from the listener ([`mixer_rules::attenuation`]), for a program that
/// shows or tests what the mixer will apply (r-interface's docs cases of Sound.RollOffMode and SoundService.RolloffScale).
pub use mixer_rules::{RollOffMode, attenuation};

#[doc(hidden)]
pub use r_object_base::in_base;
pub(crate) mod in_top;
pub(crate) use in_base::THREADS_STARTED;
#[cfg(test)]
pub(crate) use in_base::mem_available;
pub use in_base::{
    CALLER_SETTINGS, Caller, DEFAULT_MEMORY_FLOOR, MEMORY_ADVICE, available_memory, caller_gone, for_caller,
    gigabytes_text, memory_cap, memory_checkpoint, memory_floor, memory_wait, private_std_handles,
    process_commit, process_resident, release_free_memory, say, setting, since_first_checkpoint_ms, total_memory,
    wait_for_memory, worker_threads,
};
pub use in_top::{cap_memory, init_threads, report_crashes, work_here};
pub use r_object_base::mp4;
pub use r_object_base::nvenc;
pub use r_object_base::output;
#[doc(hidden)]
pub use r_object_base::par;
pub use r_object_scene::quality;
pub mod render {
    pub use r_object_render::render::*;
    pub mod beams {
        pub use r_object_effects::render::beams::*;
        #[doc(hidden)]
        pub use r_object_render::render::beams::in_render;
    }
    pub mod composite {
        pub use r_object_effects::render::composite::*;
        #[doc(hidden)]
        pub use r_object_render::render::composite::in_render;
    }
    pub mod environment {
        pub use r_object_draw::render::environment::*;
    }
    pub mod guis {
        pub use r_object_effects::render::guis::*;
        #[doc(hidden)]
        pub use r_object_render::render::guis::in_render;
        pub use r_object_render::render::guis::in_render::FrameGuis;
    }
    #[doc(hidden)]
    pub mod kept_shadows {
        pub use r_object_effects::render::kept_shadows::*;
        #[doc(hidden)]
        pub use r_object_render::render::kept_shadows::in_render;
    }
    pub mod lightgrid {
        pub use r_object_light::render::lightgrid::*;
    }
    pub mod particles {
        pub use r_object_effects::render::particles::*;
        #[doc(hidden)]
        pub use r_object_render::render::particles::in_render;
    }
    #[doc(hidden)]
    pub mod skinning {
        pub use r_object_effects::render::skinning::*;
        #[doc(hidden)]
        pub use r_object_render::render::skinning::in_render;
    }
    #[doc(hidden)]
    pub mod texels {
        pub use r_object_draw::render::texels::*;
        #[doc(hidden)]
        pub use r_object_render::render::texels::in_render;
    }
    #[doc(hidden)]
    pub mod texture_files {
        pub use r_object_effects::render::texture_files::*;
        #[doc(hidden)]
        pub use r_object_render::render::texture_files::in_render;
    }
    pub mod trails {
        pub use r_object_effects::render::trails::*;
        #[doc(hidden)]
        pub use r_object_render::render::trails::in_render;
    }
}
pub mod scene {
    pub use r_object_scene::scene::*;
    pub mod chrome {
        pub use r_object_scene::scene::chrome::*;
        #[doc(hidden)]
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
    pub use r_object_compare::scene::session;
    pub mod terrain {
        pub use r_object_scene::scene::terrain::*;
        #[doc(hidden)]
        pub use r_object_playback::scene::terrain::live;
    }
    pub use r_object_extract::scene::typed_delta;
    pub use r_object_playback::scene::playback::Playback;
}
pub use r_object_base::script;
pub mod service {
    pub use r_object_service::service::*;
}
pub mod studio {
    pub use r_object_compare::studio::*;
    #[cfg(windows)]
    pub mod calibrate {
        pub use r_object_calibrate::studio::calibrate::*;
        #[doc(hidden)]
        pub mod attacks {
            pub use r_object_compare::studio::calibrate::attacks::*;
        }
        pub use r_object_compare::studio::calibrate::exposure;
        #[doc(hidden)]
        pub mod guis {
            pub use r_object_calibrate::studio::calibrate::guis::*;
            #[doc(hidden)]
            pub use r_object_compare::studio::calibrate::guis::in_compare;
        }
        #[doc(hidden)]
        pub use r_object_compare::studio::calibrate::in_compare;
        #[doc(hidden)]
        pub mod particles {
            pub use r_object_calibrate_scenes::studio::calibrate::particles::*;
            #[doc(hidden)]
            pub use r_object_compare::studio::calibrate::particles::in_compare;
            pub use r_object_compare::studio::calibrate::particles::in_compare::{particle_model, particle_view};
        }
        #[doc(hidden)]
        pub use r_object_compare::studio::calibrate::sweep;
        pub mod timeline {
            pub use r_object_calibrate_scenes::studio::calibrate::timeline::*;
            #[doc(hidden)]
            pub use r_object_compare::studio::calibrate::timeline::in_compare;
            pub use r_object_compare::studio::calibrate::timeline::in_compare::scene;
        }
        pub use r_object_compare::studio::calibrate::in_compare::{run, experiment, cap_terms};
    }
}
#[doc(hidden)]
pub use r_object_base::testing;
pub mod video {
    pub use r_object_video::video::*;
}
pub use r_object_video::viewport;
#[cfg(r_object_x264)]
pub use r_object_base::x264;

#[cfg(test)]
mod child_environment_tests {
	/// Every child process r-object starts goes without the Open Cloud API key (`r_object_assets::hide_api_key`)
	/// but those that are r-object itself, which download for it, marked "keeps the API key": a scan of the
	/// sources, so that a new one cannot forget it.
	#[test]
	fn no_child_process_inherits_the_api_key() {
		let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
		let (mut spawns, mut unguarded) = (0, Vec::new());
		let mut folders = vec![root.join("src"), root.join("examples")];
		while let Some(folder) = folders.pop() {
			for entry in std::fs::read_dir(&folder).unwrap().flatten() {
				let path = entry.path();
				if path.is_dir() {
					folders.push(path);
					continue;
				}
				// (a tests.rs is a file's test module, as one written inside its file is left out below)
				if path.extension().is_none_or(|extension| extension != "rs") || path.ends_with("tests.rs") {
					continue;
				}
				let text = std::fs::read_to_string(&path).unwrap();
				let lines: Vec<&str> = text.lines().collect();
				let mut in_tests = false;
				for (at, line) in lines.iter().enumerate() {
					// a top-level test module (`#[cfg(test)]` or `#[cfg(all(test, ...))]`, then `mod name {`) ends at the next top-level `}`
					if line.starts_with("#[cfg(test)]") || line.starts_with("#[cfg(all(test") {
						in_tests = lines.get(at + 1).is_some_and(|next| next.starts_with("mod ") && next.trim_end().ends_with('{'));
						continue;
					}
					if in_tests {
						in_tests = *line != "}";
						continue;
					}
					if !line.contains("Command::new(") || line.trim_start().starts_with("//") {
						continue;
					}
					spawns += 1;
					let near = &lines[at.saturating_sub(3)..(at + 4).min(lines.len())];
					if !near.iter().any(|near| near.contains("hide_api_key(") || near.contains("keeps the API key")) {
						unguarded.push(format!("{}:{}", path.strip_prefix(root).unwrap().display(), at + 1));
					}
				}
			}
		}
		assert!(spawns >= 10, "the scan found only {spawns} child processes");
		assert!(unguarded.is_empty(), "child processes started with the Open Cloud API key in their environment (r_object_assets::hide_api_key): {unguarded:?}");
	}
}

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

#[cfg(test)]
mod memory_guard_tests {
	use super::{DEFAULT_MEMORY_FLOOR, memory_cap, memory_floor};
	const GIB: u64 = 1 << 30;

	#[test]
	fn linux_available_memory_counts_reclaimable_cache_and_converts_to_bytes() {
		assert_eq!(super::mem_available("MemFree: 512 kB\nMemAvailable:   8388608 kB\nCached: 10 kB\n"), Some(8 * GIB));
		assert_eq!(super::mem_available("MemAvailable: 0 kB"), Some(0));
		assert_eq!(super::mem_available("MemFree: 512 kB"), None);
		assert_eq!(super::mem_available("MemAvailable: 100 MB"), None);
		assert_eq!(super::mem_available("MemAvailable: 18446744073709551615 kB"), None);
	}

	#[test]
	fn floor_and_cap_follow_the_machine_and_the_settings() {
		// floor defaults to a flat 4 GB in every mode (no stricter beside a game); cap is 40 % with a 6 GB minimum
		assert_eq!(memory_floor(None), Some(4 * GIB));
		assert_eq!(memory_cap(62 * GIB, None), Some((62.0 * 0.4 * GIB as f64) as u64));
		assert_eq!(memory_cap(8 * GIB, None), Some(6 * GIB));
		// settings in gigabytes, 0 turning each off, anything else ignored
		assert_eq!(memory_floor(Some("2.5")), Some((2.5 * GIB as f64) as u64));
		assert_eq!(memory_floor(Some("0")), None);
		assert_eq!(memory_floor(Some("lots")), Some(DEFAULT_MEMORY_FLOOR));
		assert_eq!(memory_cap(62 * GIB, Some(" 10 ")), Some(10 * GIB));
		assert_eq!(memory_cap(62 * GIB, Some("0")), None);
		assert_eq!(memory_cap(62 * GIB, Some("lots")), Some((62.0 * 0.4 * GIB as f64) as u64));
	}
}

#[cfg(all(test, windows))]
mod crash_report_tests {
	#[test]
	fn a_crash_says_so_on_stderr() {
		// the test binary run again with this test alone, crashing on purpose (no error box)
		if std::env::var_os("R_OBJECT_TEST_CRASH").is_some() {
			super::report_crashes();
			// SAFETY: none; an access violation is the point
			unsafe {
				use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode};
				SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
				std::ptr::write_volatile(std::ptr::without_provenance_mut::<u8>(0x10), 1);
			}
			return;
		}
		let output = std::process::Command::new(std::env::current_exe().unwrap())
			.args(["--exact", "crash_report_tests::a_crash_says_so_on_stderr", "--nocapture", "--test-threads", "1"])
			.env("R_OBJECT_TEST_CRASH", "1")
			.output()
			.unwrap();
		assert!(!output.status.success());
		let stderr = String::from_utf8_lossy(&output.stderr);
		assert!(stderr.contains("r-object: crashed (pid ") && stderr.contains("an access violation, exception 0xC0000005 at 0x"), "{stderr}");
	}
}

#[cfg(all(test, windows))]
mod cap_memory_tests {
	#[test]
	fn a_capped_process_can_start_a_child_outside_its_job() {
		// the test binary run again with this test alone, capped, starting a child that breaks away
		if std::env::var_os("R_OBJECT_TEST_BREAKAWAY").is_some() {
			use std::os::windows::process::CommandExt;
			super::cap_memory();
			let mut in_job = 0;
			// SAFETY: this process's pseudo handle and an out value
			unsafe {
				windows_sys::Win32::System::JobObjects::IsProcessInJob(windows_sys::Win32::System::Threading::GetCurrentProcess(), std::ptr::null_mut(), &mut in_job);
			}
			assert!(in_job != 0, "cap_memory made no job");
			const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
			let status = std::process::Command::new("cmd").args(["/c", "exit"]).creation_flags(CREATE_BREAKAWAY_FROM_JOB).status();
			assert!(status.as_ref().is_ok_and(|status| status.success()),"breaking away from the memory cap's job was refused: {status:?}");
			return;
		}
		let output = std::process::Command::new(std::env::current_exe().unwrap())
			.args(["--exact", "cap_memory_tests::a_capped_process_can_start_a_child_outside_its_job", "--nocapture", "--test-threads", "1"])
			.env("R_OBJECT_TEST_BREAKAWAY", "1")
			.env("R_OBJECT_MAX_MEMORY_GB", "64")
			.output()
			.unwrap();
		assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
	}
}
