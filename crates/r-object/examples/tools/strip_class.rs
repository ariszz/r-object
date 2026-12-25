// Copies a model (or one instance of a place, by path) without the instances of some classes, e.g. a
// unit without its ParticleEmitters to compare renders with and without them; `--anchor` anchors every part:
//   cargo run -p r-object --release --example tools -- strip_class <in> <out.rbxm> [--select <path>] [--anchor] <Class>...
pub fn main() -> anyhow::Result<()> {
	let mut args = std::env::args().skip(1);
	let input = args.next().expect("input");
	let output = args.next().expect("output");
	let mut select = None;
	let mut anchor = false;
	let mut classes = Vec::new();
	while let Some(arg) = args.next() {
		if arg == "--select" {
			select = args.next();
		} else if arg == "--anchor" {
			anchor = true;
		} else {
			classes.push(arg);
		}
	}
	let mut document = r_object::scene::load::read_file(std::path::Path::new(&input))?;
	if let Some(select) = &select {
		document.select(select)?;
	}
	// the outermost of each kind: an instance goes with its descendants (nested Bones)
	let mut doomed = Vec::new();
	let mut parts = Vec::new();
	let mut stack = document.roots.clone();
	while let Some(referent) = stack.pop() {
		let Some(instance) = document.dom.get_by_ref(referent) else { continue };
		if classes.iter().any(|class| instance.class == class.as_str()) {
			doomed.push(referent);
			continue;
		}
		if anchor && instance.properties.contains_key(&rbx_dom_weak::ustr("Anchored")) {
			parts.push(referent);
		}
		stack.extend(instance.children().iter().copied());
	}
	for referent in &doomed {
		document.dom.destroy(*referent);
	}
	for referent in &parts {
		if let Some(instance) = document.dom.get_by_ref_mut(*referent) {
			instance.properties.insert(rbx_dom_weak::ustr("Anchored"), rbx_dom_weak::types::Variant::Bool(true));
		}
	}
	let roots: Vec<_> = document.roots.iter().copied().filter(|root| document.dom.get_by_ref(*root).is_some()).collect();
	let mut bytes = Vec::new();
	rbx_binary::to_writer(&mut bytes, &document.dom, &roots).map_err(|error| anyhow::anyhow!("{error}"))?;
	std::fs::write(&output, bytes)?;
	println!("removed {} instances{}", doomed.len(), if anchor { format!(", {} parts anchored", parts.len()) } else { String::new() });
	Ok(())
}
