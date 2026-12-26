	use super::*;

	#[test]
	fn rates_are_ffmpegs_fractions() {
		assert_eq!(frame_rate(30.0), (30, 1));
		assert_eq!(frame_rate(29.97), (2997, 100));
		assert_eq!(frame_rate(12.5), (25, 2));
		assert_eq!(frame_rate(60.0), (60, 1));
	}

	#[test]
	fn an_mp4_holds_its_frames_and_index() {
		let dir = std::env::temp_dir().join(format!("r-object-mp4-test-{}", std::process::id()));
		std::fs::create_dir_all(&dir).unwrap();
		let path = dir.join("clip.mp4");
		let sps = [0x67, 0x42, 0xc0, 0x1e, 0xda];
		let pps = [0x68, 0xce, 0x0f, 0xc8];
		let mut writer = Mp4Writer::create(&path, 64, 48, (30, 1), &sps, &pps, 3, "r-object x264", false).unwrap();
		for (index, size) in [10usize, 20, 30].into_iter().enumerate() {
			writer.write(&vec![index as u8 + 1; size], index == 0).unwrap();
		}
		writer.finish().unwrap();
		let bytes = std::fs::read(&path).unwrap();
		// ftyp, moov, free, mdat in that order; the mdat's 64-bit size covers its frames
		let mut offset = 0usize;
		let mut kinds = Vec::new();
		while offset < bytes.len() {
			let mut size = u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) as u64;
			let kind = String::from_utf8_lossy(&bytes[offset + 4..offset + 8]).into_owned();
			if size == 1 {
				size = u64::from_be_bytes(bytes[offset + 8..offset + 16].try_into().unwrap());
				assert_eq!(size, 16 + 60);
			}
			kinds.push(kind);
			offset += size as usize;
		}
		assert_eq!(kinds, ["ftyp", "moov", "free", "mdat"]);
		assert_eq!(offset, bytes.len());
		let find = |kind: &str| bytes.windows(4).position(|window| window == kind.as_bytes());
		for kind in ["mvhd", "tkhd", "elst", "mdhd", "hdlr", "avcC", "colr", "stts", "stss", "stsz", "stco"] {
			assert!(find(kind).is_some(), "{kind}");
		}
		// the frames where the index says
		let stco = find("stco").unwrap();
		let first = u32::from_be_bytes(bytes[stco + 12..stco + 16].try_into().unwrap()) as usize;
		assert_eq!(&bytes[first..first + 10], &[1u8; 10]);
		assert!(find("ctts").is_none(), "frames in display order have no composition offsets");
		assert!(Mp4Writer::create(&path, 64, 48, (30, 1), &sps, &pps, 1, "r-object x264", false).unwrap().finish().is_err(), "a frame short");
		// decoded I P B B, shown I B B P: each frame's offset from its decode time, the edit a frame in
		let mut writer = Mp4Writer::create(&path, 64, 48, (30, 1), &sps, &pps, 4, "r-object nvenc", true).unwrap();
		for (index, display) in [0usize, 3, 1, 2].into_iter().enumerate() {
			writer.write_at(&[index as u8; 8], index == 0, display).unwrap();
		}
		writer.finish().unwrap();
		let bytes = std::fs::read(&path).unwrap();
		let at = |kind: &str| bytes.windows(4).position(|window| window == kind.as_bytes()).unwrap();
		let word = |offset: usize| u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap());
		let ctts = at("ctts");
		assert_eq!(word(ctts + 8), 4);
		assert_eq!([word(ctts + 16), word(ctts + 24), word(ctts + 32), word(ctts + 40)], [512, 3 * 512, 0, 0]);
		assert_eq!(word(at("elst") + 16), 512, "the edit starts at the first frame shown");
		let mut writer = Mp4Writer::create(&path, 64, 48, (30, 1), &sps, &pps, 2, "r-object x264", false).unwrap();
		assert!(writer.write_at(&[0; 8], true, 1).is_err(), "out of order where none was said");
		std::fs::remove_dir_all(&dir).unwrap();
	}

	#[test]
	fn an_mp4_embeds_an_aac_track_directly() {
		let Some(ffmpeg) = crate::video::find_ffmpeg() else {
			eprintln!("skipped: no ffmpeg");
			return;
		};
		let dir = std::env::temp_dir().join(format!("r-object-mp4-audio-test-{}", std::process::id()));
		std::fs::create_dir_all(&dir).unwrap();
		let m4a = dir.join("audio.m4a");
		let status = std::process::Command::new(&ffmpeg)
			.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=f=440:r=48000:d=0.5", "-ac", "2", "-c:a", "aac", "-b:a", "128k", "-f", "mp4"])
			.arg(&m4a)
			.status()
			.unwrap();
		assert!(status.success());
		let audio = AudioTrack::from_mp4(&m4a).unwrap();
		assert!(audio.sample_count >= 24 && !audio.samples.is_empty());

		let path = dir.join("clip.mp4");
		let sps = [0x67, 0x42, 0xc0, 0x1e, 0xda];
		let pps = [0x68, 0xce, 0x0f, 0xc8];
		let mut writer = Mp4Writer::create_for_audio(&path, 64, 48, (30, 1), &sps, &pps, 15, "r-object x264", false, 24_000).unwrap();
		for index in 0..15usize {
			writer.write(&[index as u8 + 1; 16], index == 0).unwrap();
		}
		assert!(writer.finish_with_audio(&audio).unwrap(), "AAC track fits in faststart room");
		assert_eq!(crate::audio::tracks_in(&path, "mp4").unwrap(), (1, 1));
		// Check top-level layout: ftyp, moov, free, mdat
		let bytes = std::fs::read(&path).unwrap();
		let kinds: Vec<[u8; 4]> = mp4_boxes(&bytes).map(|(kind, _, _)| kind).collect();
		assert_eq!(kinds, [*b"ftyp", *b"moov", *b"free", *b"mdat"]);
		// Room too small falls back cleanly without error
		let fallback = dir.join("fallback.mp4");
		let mut writer = Mp4Writer::create_for_audio(&fallback, 64, 48, (30, 1), &sps, &pps, 15, "r-object x264", false, 0).unwrap();
		writer.room = 64;
		for index in 0..15usize {
			writer.write(&[index as u8 + 1; 16], index == 0).unwrap();
		}
		assert!(!writer.finish_with_audio(&audio).unwrap(), "overflow returns false for remux fallback");
		assert_eq!(crate::audio::tracks_in(&fallback, "mp4").unwrap(), (1, 0));
		std::fs::remove_dir_all(&dir).unwrap();
	}
