//! What is kept of each call of an emitter for as long as the scene lives: its clocks at it ([`super::ScaleCurve`]), say. Every sweep takes a copy.

use std::sync::Arc;

/// How much of a [`Grown`] a copy of it doesn't share.
const ALONE: usize = 256;

/// A list that gets longer at its end. Its copies share what they have in common, but for less than [`ALONE`] of it.
#[doc(hidden)]
#[derive(Debug)]
pub struct Grown<T> {
	/// [`ALONE`] of it each
	shared: Arc<Vec<Arc<[T]>>>,
	last: Vec<T>,
}

impl<T> Default for Grown<T> {
	fn default() -> Self {
		Self { shared: Arc::default(), last: Vec::new() }
	}
}

impl<T: Copy> Clone for Grown<T> {
	fn clone(&self) -> Self {
		super::visited(self.last.len());
		Self { shared: self.shared.clone(), last: self.last.clone() }
	}
}

impl<T: Copy + PartialEq> PartialEq for Grown<T> {
	fn eq(&self, other: &Self) -> bool {
		self.len() == other.len() && self.iter().eq(other.iter())
	}
}

impl<T: Copy> FromIterator<T> for Grown<T> {
	fn from_iter<I: IntoIterator<Item = T>>(from: I) -> Self {
		let mut list = Self::default();
		from.into_iter().for_each(|value| list.push(value));
		super::visited(list.len());
		list
	}
}

impl<T: Copy> Grown<T> {
	#[doc(hidden)]
	pub fn len(&self) -> usize {
		self.shared.len() * ALONE + self.last.len()
	}

	pub(super) fn get(&self, index: usize) -> Option<T> {
		match self.shared.get(index / ALONE) {
			Some(shared) => Some(shared[index % ALONE]),
			None => self.last.get(index - self.shared.len() * ALONE).copied(),
		}
	}

	pub(super) fn last(&self) -> Option<T> {
		self.last.last().or_else(|| self.shared.last()?.last()).copied()
	}

	pub(super) fn iter(&self) -> impl Iterator<Item = T> + '_ {
		self.shared.iter().flat_map(|shared| shared.iter()).chain(&self.last).copied()
	}

	/// How many of its first ones `before` holds for, as [`slice::partition_point`].
	pub(super) fn partition_point(&self, before: impl Fn(&T) -> bool) -> usize {
		let whole = self.shared.partition_point(|shared| before(&shared[ALONE - 1]));
		whole * ALONE + self.shared.get(whole).map_or(&self.last[..], |shared| shared).partition_point(before)
	}

	/// The last one `before` holds for.
	pub(super) fn last_before(&self, before: impl Fn(&T) -> bool) -> Option<T> {
		self.last().filter(&before).or_else(|| self.get(self.partition_point(before).checked_sub(1)?))
	}

	pub(super) fn push(&mut self, value: T) {
		self.last.push(value);
		if self.last.len() == ALONE {
			let last = std::mem::take(&mut self.last);
			self.shared_list().push(last.into());
		}
	}

	/// Keeps the first `count`.
	pub(super) fn truncate(&mut self, count: usize) {
		let whole = count / ALONE;
		if whole < self.shared.len() {
			let shared = self.shared_list();
			let last = shared[whole][..count % ALONE].to_vec();
			shared.truncate(whole);
			self.last = last;
			super::visited(count % ALONE);
		} else {
			self.last.truncate(count - whole * ALONE);
		}
	}

	/// Lets go of the first `count`, but for less than [`ALONE`] of them.
	pub(super) fn forget(&mut self, count: usize) {
		let whole = (count / ALONE).min(self.shared.len());
		if whole > 0 {
			self.shared_list().drain(..whole);
		}
	}

	fn shared_list(&mut self) -> &mut Vec<Arc<[T]>> {
		if Arc::get_mut(&mut self.shared).is_none() {
			super::visited(self.shared.len());
		}
		Arc::make_mut(&mut self.shared)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// It is the list it was made from, with its copies as long as they were, and a copy of a long one shares all but its end.
	#[test]
	fn a_list_that_grows_shares_what_its_copies_have_too() {
		let (mut list, mut whole, mut copies) = (Grown::default(), Vec::new(), Vec::new());
		for i in 0..3 * ALONE + 7 {
			if i % 100 == 0 {
				copies.push((list.clone(), whole.clone()));
			}
			list.push(i / 2);
			whole.push(i / 2);
		}
		copies.push((list.clone(), whole.clone()));
		for (list, whole) in &copies {
			assert!(list.len() == whole.len() && list.iter().eq(whole.iter().copied()) && list.last() == whole.last().copied());
			for at in 0..=whole.len() {
				assert_eq!(list.get(at), whole.get(at).copied());
				let before = |value: &usize| *value < at;
				assert_eq!(list.partition_point(before), whole.partition_point(before));
				assert_eq!(list.last_before(before), whole[..whole.partition_point(before)].last().copied());
			}
			assert!(*list == whole.iter().copied().collect::<Grown<_>>());
		}
		for count in [0, 5, ALONE, ALONE + 9, 3 * ALONE, 3 * ALONE + 2, whole.len()] {
			let mut copy = list.clone();
			copy.truncate(count);
			assert!(copy.len() == count && copy.iter().eq(whole[..count].iter().copied()));
			copy.push(1);
			assert!(copy.len() == count + 1 && copy.last() == Some(1) && list.len() == whole.len());
		}
		let visits = super::super::visits();
		let mut copy = list.clone();
		assert!(super::super::visits() - visits < ALONE);
		copy.forget(ALONE + 3);
		assert!(copy.iter().eq(whole[ALONE..].iter().copied()) && list.len() == whole.len());
	}
}
