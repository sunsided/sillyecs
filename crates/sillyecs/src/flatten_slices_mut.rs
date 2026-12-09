use std::iter::FusedIterator;

/// A mutable iterator over a slice of slices.
///
/// Presents the inner slices as one contiguous set of mutable references.
///
/// Every item is yielded at most once and the iterator cannot be rewound, so no two
/// references it hands out ever alias.
pub struct FlattenSlicesMut<'a, T> {
    /// The slices to iterate, in order.
    slices: Box<[&'a mut [T]]>,
    /// The position of the next item: (slice index, element index). Only moves forward.
    front: (usize, usize),
}

impl<'a, T> FlattenSlicesMut<'a, T> {
    /// Creates an iterator over `slices`, in order.
    pub fn new<const N: usize>(slices: [&'a mut [T]; N]) -> Self {
        Self {
            slices: Box::new(slices),
            front: (0, 0),
        }
    }
}

impl<'a, T> Iterator for FlattenSlicesMut<'a, T> {
    type Item = &'a mut T;

    fn next(&mut self) -> Option<Self::Item> {
        while self.front.0 < self.slices.len() {
            let (slice_idx, elem_idx) = self.front;
            let slice = &mut self.slices[slice_idx];

            if elem_idx < slice.len() {
                // SAFETY: `front` only moves forward, so each item is handed out exactly
                // once and the returned references never alias.
                let item = unsafe {
                    self.front.1 += 1;

                    if self.front.1 >= slice.len() {
                        self.front.0 += 1;
                        self.front.1 = 0;
                    }

                    let ptr = slice.as_mut_ptr().add(elem_idx);
                    &mut *ptr
                };

                return Some(item);
            } else {
                // Skip empty or exhausted slice
                self.front.0 += 1;
                self.front.1 = 0;
            }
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

impl<'a, T> ExactSizeIterator for FlattenSlicesMut<'a, T> {}
impl<'a, T> FusedIterator for FlattenSlicesMut<'a, T> {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Iterates all slices in order, skipping empty ones, and writes through the items.
    #[test]
    fn test_forward() {
        let mut s1 = [1, 2];
        let mut s2 = [3];
        let mut s3: [i32; 0] = [];
        let mut s4 = [4, 5, 6];

        let mut iter = FlattenSlicesMut::new([&mut s1[..], &mut s2, &mut s3, &mut s4]);
        assert_eq!(iter.len(), 6);
        assert_eq!(iter.size_hint(), (6, Some(6)));

        *iter.next().unwrap() = 10;
        assert_eq!(iter.len(), 5);
        for item in iter {
            *item += 100;
        }

        assert_eq!((s1, s2, s4), ([10, 102], [103], [104, 105, 106]));
    }
}
