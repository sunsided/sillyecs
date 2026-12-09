use std::iter::FusedIterator;

/// An iterator over a slice of slices.
///
/// Presents the inner slices as one contiguous set of data. Use `.copied()` to iterate values
/// of a [`Copy`] type, such as entity IDs.
#[derive(Debug)]
pub struct FlattenSlices<'a, T> {
    /// The slices to iterate, in order.
    slices: Box<[&'a [T]]>,
    /// The position of the next item: (slice index, element index).
    front: (usize, usize),
}

impl<'a, T> FlattenSlices<'a, T> {
    /// Creates an iterator over `slices`, in order.
    pub fn new<const N: usize>(slices: [&'a [T]; N]) -> Self {
        Self {
            slices: Box::new(slices),
            front: (0, 0),
        }
    }

    /// Restarts the iteration from the first item.
    pub fn reset(&mut self) {
        self.front = (0, 0);
    }
}

impl<'a, T> Iterator for FlattenSlices<'a, T> {
    type Item = &'a T;

    fn next(&mut self) -> Option<Self::Item> {
        while self.front.0 < self.slices.len() {
            let (slice_idx, elem_idx) = self.front;
            let slice = &self.slices[slice_idx];

            if elem_idx < slice.len() {
                self.front.1 += 1;

                if self.front.1 >= slice.len() {
                    self.front.0 += 1;
                    self.front.1 = 0;
                }

                return Some(&slice[elem_idx]);
            }

            self.front.0 += 1;
            self.front.1 = 0;
        }

        None
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let mut count = 0;
        for i in self.front.0..self.slices.len() {
            let slice = &self.slices[i];
            let start = if i == self.front.0 { self.front.1 } else { 0 };
            count += slice.len().saturating_sub(start);
        }
        (count, Some(count))
    }
}

impl<'a, T> ExactSizeIterator for FlattenSlices<'a, T> {}
impl<'a, T> FusedIterator for FlattenSlices<'a, T> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_forward() {
        let s1 = &[1, 2][..];
        let s2 = &[3][..];
        let s3 = &[][..];
        let s4 = &[4, 5, 6][..];

        let iter = FlattenSlices::new([s1, s2, s3, s4]);

        let size = iter.len();
        assert_eq!(size, 6);
        assert_eq!(iter.size_hint(), (6, Some(6)));

        assert_eq!(iter.copied().collect::<Vec<i32>>(), &[1, 2, 3, 4, 5, 6]);
    }
}
