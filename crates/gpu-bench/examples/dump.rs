//! Writes one test matrix for other solvers: `dump THICKNESS FILE`.
//! Little-endian: n and entry count (u64), row pointers and column indices (i32, upper triangle by
//! rows), values and right-hand side (f64).
use std::io::Write;

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(t), Some(path)) = (args.next().and_then(|t| t.parse().ok()), args.next()) else {
        eprintln!("usage: dump THICKNESS FILE");
        std::process::exit(2);
    };
    let a = gpu_bench::fem::board(t, 20.0).matrix;
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    for v in [a.n as u64, a.values.len() as u64] {
        f.write_all(&v.to_le_bytes())?;
    }
    for v in a.row_ptr.iter().chain(&a.col_idx) {
        f.write_all(&v.to_le_bytes())?;
    }
    for v in a.values.iter().chain(&gpu_bench::fem::right_hand_side(a.n)) {
        f.write_all(&v.to_le_bytes())?;
    }
    f.flush()
}
