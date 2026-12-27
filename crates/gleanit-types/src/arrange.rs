//! 稳定排序，顺序与标准库的 `sort_by` 相同。
//!
//! 标准库为每一种元素类型各生成约 4 KB 的排序代码；这里只排下标，那一份代码全程序共用，
//! 每种类型只多出比较与交换。

use std::cmp::Ordering;

pub trait Arrange<T> {
    fn arrange_by(&mut self, compare: impl FnMut(&T, &T) -> Ordering);

    fn arrange_by_key<K: Ord>(&mut self, mut key: impl FnMut(&T) -> K) {
        self.arrange_by(|a, b| key(a).cmp(&key(b)));
    }
}

impl<T> Arrange<T> for [T] {
    fn arrange_by(&mut self, mut compare: impl FnMut(&T, &T) -> Ordering) {
        let order = ordered(self.len(), &mut |a, b| compare(&self[a], &self[b]));
        place(order, &mut |a, b| self.swap(a, b));
    }
}

fn ordered(len: usize, compare: &mut dyn FnMut(usize, usize) -> Ordering) -> Vec<usize> {
    let mut order: Vec<usize> = (0..len).collect();
    order.sort_by(|a, b| compare(*a, *b));
    order
}

/// `order[i]` 是该放到第 `i` 位的元素原来的位置；沿着每个环依次换到位。
fn place(mut order: Vec<usize>, swap: &mut dyn FnMut(usize, usize)) {
    for start in 0..order.len() {
        let mut at = start;
        loop {
            let from = std::mem::replace(&mut order[at], at);
            if from == start {
                break;
            }
            swap(at, from);
            at = from;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_standard_stable_sort() {
        let mut seed = 7_u32;
        for len in [0, 1, 2, 3, 20, 257] {
            let mut ours: Vec<(u32, usize)> = (0..len)
                .map(|at| {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    (seed >> 28, at)
                })
                .collect();
            let mut theirs = ours.clone();
            ours.arrange_by_key(|(key, _)| *key);
            theirs.sort_by_key(|(key, _)| *key);
            assert_eq!(ours, theirs);
        }
    }
}
