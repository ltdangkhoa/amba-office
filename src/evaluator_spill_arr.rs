//! The array value of dynamic arrays ([`Arr`]): a rectangle of values in which an element may
//! be an Excel error or a logical (`TRUE`/`FALSE` from a comparison), as in Excel 365.

use super::super::super::Val;

/// One element of an array: a value or an Excel error (`#N/A`).
pub(crate) type Cell = Result<Val, &'static str>;

/// A rectangle of values, row-major. An element may be an Excel error (`=1/A1:A3` with a 0
/// in A2): `errs` is empty while no element is one, else it has one slot per element.
/// Logicals are [`Val::Bool`] elements, which aggregates skip (`SUM(A1:A3>1)` is 0 in Excel,
/// `SUM(--(A1:A3>1))` counts).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Arr {
    pub(crate) rows: usize,
    pub(crate) cols: usize,
    vals: Vec<Val>,
    errs: Vec<Option<&'static str>>,
}

impl Arr {
    pub(crate) fn scalar(v: Val) -> Self {
        Self::new(1, 1, vec![v])
    }

    /// `TRUE` or `FALSE`.
    pub(crate) fn logical(b: bool) -> Self {
        Self::scalar(Val::Bool(b))
    }

    /// A single Excel error.
    pub(crate) fn error(kind: &'static str) -> Self {
        Self::from_cells(1, 1, vec![Err(kind)])
    }

    pub(crate) fn new(rows: usize, cols: usize, vals: Vec<Val>) -> Self {
        debug_assert_eq!(rows * cols, vals.len());
        Self {
            rows,
            cols,
            vals,
            errs: Vec::new(),
        }
    }

    /// An array of values and errors, row-major.
    pub(crate) fn from_cells(rows: usize, cols: usize, cells: Vec<Cell>) -> Self {
        debug_assert_eq!(rows * cols, cells.len());
        let mut errs = Vec::new();
        let mut vals = Vec::with_capacity(cells.len());
        for (k, c) in cells.into_iter().enumerate() {
            match c {
                Ok(v) => vals.push(v),
                Err(e) => {
                    if errs.is_empty() {
                        errs = vec![None; rows * cols];
                    }
                    errs[k] = Some(e);
                    vals.push(Val::Empty);
                }
            }
        }
        Self {
            rows,
            cols,
            vals,
            errs,
        }
    }

    /// The Excel error of an element, if it is one.
    pub(crate) fn err(&self, i: usize, j: usize) -> Option<&'static str> {
        self.errs.get(i * self.cols + j).copied().flatten()
    }

    /// The first error of the array (row by row), if any.
    pub(crate) fn first_err(&self) -> Option<&'static str> {
        self.errs.iter().flatten().next().copied()
    }

    /// An element as a value or its error.
    pub(crate) fn cell(&self, i: usize, j: usize) -> Cell {
        match self.err(i, j) {
            Some(e) => Err(e),
            None => Ok(self.get(i, j).clone()),
        }
    }

    /// The element at `(i, j)` of the shape an operation stretched this array to: a single
    /// row or column repeats, and a place past a longer side is `#N/A`, as in Excel.
    pub(crate) fn stretched(&self, i: usize, j: usize) -> Cell {
        let i = if self.rows == 1 { 0 } else { i };
        let j = if self.cols == 1 { 0 } else { j };
        if i >= self.rows || j >= self.cols {
            return Err("#N/A");
        }
        self.cell(i, j)
    }

    pub(crate) fn get(&self, i: usize, j: usize) -> &Val {
        &self.vals[i * self.cols + j]
    }

    /// The rows `idx` in that order, with their errors.
    pub(crate) fn take_rows(&self, idx: &[usize]) -> Self {
        let mut out = Self::new(0, self.cols, Vec::new());
        out.rows = idx.len();
        for &i in idx {
            for j in 0..self.cols {
                out.push_from(self, i, j);
            }
        }
        out
    }

    pub(crate) fn transpose(&self) -> Self {
        let mut out = Self::new(0, self.rows, Vec::new());
        out.rows = self.cols;
        for j in 0..self.cols {
            for i in 0..self.rows {
                out.push_from(self, i, j);
            }
        }
        out
    }

    /// Appends element `(i, j)` of `src` (row-major building), keeping its error.
    fn push_from(&mut self, src: &Self, i: usize, j: usize) {
        let k = self.vals.len();
        self.vals.push(src.get(i, j).clone());
        if let Some(e) = src.err(i, j) {
            if self.errs.len() < k + 1 {
                self.errs.resize(k + 1, None);
            }
            self.errs[k] = Some(e);
        }
    }
}
