// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tables of numbers multiplied by each other, which is nearly all that a network does. A Mac has circuits of its own for it, and only
//! its Accelerate framework reaches them: three times the speed of the processor's ordinary arithmetic. Everywhere else `rten`'s does it.

/// A table in a row of numbers: from one of its rows to the next are `step` numbers.
#[derive(Clone, Copy)]
pub(crate) struct Table<'a> {
    pub data: &'a [f32],
    pub rows: usize,
    pub cols: usize,
    pub step: usize,
}

impl<'a> Table<'a> {
    pub fn new(data: &'a [f32], rows: usize, cols: usize) -> Self { Self::spread(data, rows, cols, cols) }

    /// A table whose rows lie apart.
    pub fn spread(data: &'a [f32], rows: usize, cols: usize, step: usize) -> Self {
        assert!(rows > 0 && cols > 0 && cols <= step && data.len() >= (rows - 1) * step + cols, "the table is not all there");
        Table { data, rows, cols, step }
    }
}

/// `out` becomes `a` times `b` turned over (its rows for columns), times `scale`.
pub(crate) fn times_turned(out: &mut [f32], a: Table, b: Table, scale: f32) { multiply(out, a, b, true, scale); }

/// `out` becomes `a` times `b`.
pub(crate) fn times(out: &mut [f32], a: Table, b: Table) { multiply(out, a, b, false, 1.0); }

fn multiply(out: &mut [f32], a: Table, b: Table, turned: bool, scale: f32) {
    let (inner, cols) = if turned { (b.cols, b.rows) } else { (b.rows, b.cols) };
    assert!(a.cols == inner && out.len() == a.rows * cols, "the tables do not fit");
    arithmetic(out, a, b, turned, scale, cols);
}

#[cfg(target_os = "macos")]
fn arithmetic(out: &mut [f32], a: Table, b: Table, turned: bool, scale: f32, cols: usize) {
    #[link(name = "Accelerate", kind = "framework")]
    unsafe extern "C" {
        fn cblas_sgemm(
            order: i32, turn_a: i32, turn_b: i32, m: i32, n: i32, k: i32, alpha: f32, a: *const f32, lda: i32, b: *const f32, ldb: i32, beta: f32,
            c: *mut f32, ldc: i32,
        );
    }
    // Rows after rows; as it is; turned over.
    const ROWS: i32 = 101;
    const PLAIN: i32 = 111;
    const TURNED: i32 = 112;
    // SAFETY: both tables hold every number that the call reads (`Table::spread`), and `out` all that it writes (`multiply`).
    unsafe {
        cblas_sgemm(
            ROWS, PLAIN, if turned { TURNED } else { PLAIN }, a.rows as i32, cols as i32, a.cols as i32, scale, a.data.as_ptr(), a.step as i32, b.data.as_ptr(),
            b.step as i32, 0.0, out.as_mut_ptr(), cols as i32,
        );
    }
}

#[cfg(not(target_os = "macos"))]
fn arithmetic(out: &mut [f32], a: Table, b: Table, turned: bool, scale: f32, _: usize) { portable(out, a, b, turned, scale); }

#[cfg(any(test, not(target_os = "macos")))]
fn portable(out: &mut [f32], a: Table, b: Table, turned: bool, scale: f32) {
    use rten_gemm::{GemmExecutor, GemmInputA, GemmInputB, GemmOptions};
    use rten_tensor::NdTensorView;
    thread_local! { static ENGINE: GemmExecutor = GemmExecutor::default(); }
    fn view<'a>(t: &Table<'a>) -> NdTensorView<'a, f32, 2> {
        NdTensorView::from_data_with_strides([t.rows, t.cols], &t.data[..(t.rows - 1) * t.step + t.cols], [t.step, 1]).expect("the table is all there")
    }
    let (a, b) = (view(&a), if turned { view(&b).transposed() } else { view(&b) });
    let options = GemmOptions { alpha: scale, ..GemmOptions::default() };
    ENGINE.with(|e| e.gemm(out, GemmInputA::Unpacked(a), GemmInputB::Unpacked(b), options)).expect("the tables fit");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ways_of_multiplying_give_what_it_is() {
        let number = |k: usize| ((k * 7919) % 1000) as f32 / 500.0 - 1.0;
        let (rows, inner, cols) = (37, 64, 51);
        let a: Vec<f32> = (0..rows * 80).map(number).collect();
        let b: Vec<f32> = (0..90 * 90).map(|k| number(k + 13)).collect();
        for turned in [false, true] {
            let (a, b) = (Table::spread(&a, rows, inner, 80), if turned { Table::spread(&b, cols, inner, 90) } else { Table::spread(&b, inner, cols, 90) });
            let at = |t: Table, r: usize, c: usize| t.data[r * t.step + c];
            let truth: Vec<f32> = (0..rows * cols)
                .map(|k| 0.5 * (0..inner).map(|i| at(a, k / cols, i) * if turned { at(b, k % cols, i) } else { at(b, i, k % cols) }).sum::<f32>())
                .collect();
            let (mut one, mut two) = (vec![9.0; rows * cols], vec![9.0; rows * cols]);
            multiply(&mut one, a, b, turned, 0.5);
            portable(&mut two, a, b, turned, 0.5);
            for got in [one, two] { assert!(got.iter().zip(&truth).all(|(a, b)| (a - b).abs() < 1e-4)); }
        }
    }
}
