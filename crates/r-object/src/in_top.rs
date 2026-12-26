//! What the crate `top` has of `crate`, which itself is in the package

use super::*;

/// Starts rayon's global pool with [`worker_threads`] threads (rayon's own default is one a logical
/// processor): the first thing a program on this library does, before any parallel work.
pub fn init_threads() {
	let _ = rayon::ThreadPoolBuilder::new().num_threads(worker_threads()).thread_name(|index| format!("r-object-pool-{index}")).build_global();
	THREADS_STARTED.store(true, std::sync::atomic::Ordering::Release);
}

/// What a process that does a command's work itself sets up, once: its memory cap ([`cap_memory`]) and
/// its thread pool ([`init_threads`]). A command whose work the render service does goes without them
/// (a job object and a pool of threads to send a request and print its answer) and calls this if it
/// comes to do the work here after all.
pub fn work_here() {
	static ONCE: std::sync::Once = std::sync::Once::new();
	ONCE.call_once(|| {
		cap_memory();
		init_threads();
	});
}

/// Has a crash the process cannot report itself (an access violation in a driver, say) say so on stderr
/// as it ends: the exception, its address and the process (a render service's stderr is its serve.log).
/// Panics and allocation failures say so already; a process that ended silent left its caller a failure
/// with nothing after it ("r-object render failed:").
pub fn report_crashes() {
	#[cfg(windows)]
	// SAFETY: installs a function that only formats into a stack buffer and writes it to stderr
	unsafe {
		windows_sys::Win32::System::Diagnostics::Debug::SetUnhandledExceptionFilter(Some(crashed));
	}
}

#[cfg(windows)]
unsafe extern "system" fn crashed(info: *const windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS) -> i32 {
	use std::io::Write;
	// SAFETY: the system hands the filter the exception's record, read once if present
	let (code, address) = unsafe { info.as_ref().and_then(|info| info.ExceptionRecord.as_ref()).map_or((0, 0), |record| (record.ExceptionCode as u32, record.ExceptionAddress as usize)) };
	let name = match code {
		0xC000_0005 => "an access violation",
		0xC000_00FD => "a stack overflow",
		0xC000_0017 | 0xC000_012D => "out of memory",
		0xC000_001D => "an illegal instruction",
		0xC000_0094 => "an integer division by zero",
		0xC000_0409 => "a fail-fast abort",
		_ => "an exception",
	};
	// no allocation here: the heap may be what failed
	let mut buffer = [0u8; 256];
	let length = {
		let mut cursor: &mut [u8] = &mut buffer;
		let _ = writeln!(cursor, "r-object: crashed (pid {}): {name}, exception 0x{code:08X} at 0x{address:X}", std::process::id());
		256 - cursor.len()
	};
	// SAFETY: this process's stderr handle and a buffer of `length` bytes
	unsafe {
		use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE};
		let mut written = 0u32;
		windows_sys::Win32::Storage::FileSystem::WriteFile(GetStdHandle(STD_ERROR_HANDLE), buffer.as_ptr(), length as u32, &mut written, std::ptr::null_mut());
	}
	// EXCEPTION_CONTINUE_SEARCH: the process ends as it would have
	0
}

/// Caps this process's committed memory at [`memory_cap`] with a Windows job object, so a job that
/// grows past it fails with an allocation error instead of the machine paging until it stalls. The
/// processes it starts (ffmpeg, r-interface, a service) are each capped alike; a process already in a job
/// keeps the stricter of the two caps. The job lets a child break away when it asks to: the render
/// service does (service::client::spawn_detached) to outlive its caller, and refused, it was started
/// inside this job, so a caller's kill-on-close job (Node's, around every process it spawns) ended the
/// service with the caller and each command started a new one (~2 s instead of under 0.1).
pub fn cap_memory() {
	#[cfg(windows)]
	// SAFETY: a job object made, set and joined by this process; its handle stays open for its life
	unsafe {
		use windows_sys::Win32::Foundation::CloseHandle;
		use windows_sys::Win32::System::JobObjects::{
			AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
			JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
		};
		use windows_sys::Win32::System::Threading::GetCurrentProcess;
		let Some(total) = total_memory() else { return };
		let Some(cap) = memory_cap(total, std::env::var("R_OBJECT_MAX_MEMORY_GB").ok().as_deref()) else {
			return;
		};
		let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
		if job.is_null() {
			return;
		}
		let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
		info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
		info.ProcessMemoryLimit = cap as usize;
		let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
		if SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const std::ffi::c_void, size) == 0
			|| AssignProcessToJobObject(job, GetCurrentProcess()) == 0
		{
			CloseHandle(job);
		}
	}
}
