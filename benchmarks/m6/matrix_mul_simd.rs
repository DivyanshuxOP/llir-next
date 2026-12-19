use std::env;

fn main() {
    let n: usize = env::var("M6_MAT_N")
        .unwrap_or_else(|_| "96".to_string())
        .parse()
        .expect("M6_MAT_N must be an integer");
    let nn = n.checked_mul(n).expect("matrix size overflow");

    let mut a_int = Vec::with_capacity(nn);
    let mut b_int = Vec::with_capacity(nn);
    for idx in 0..nn {
        a_int.push(((idx + 1) % 17) as i32);
        b_int.push(((idx * 3 + 2) % 13) as i32);
    }
    let a: Vec<f32> = a_int.iter().map(|&value| value as f32).collect();
    let b: Vec<f32> = b_int.iter().map(|&value| value as f32).collect();
    let mut c = vec![0.0f32; nn];

    let tile = 64usize;
    for r0 in (0..n).step_by(tile) {
        let r_end = (r0 + tile).min(n);
        for t0 in (0..n).step_by(tile) {
            let t_end = (t0 + tile).min(n);
            for c0 in (0..n).step_by(tile) {
                let c_end = (c0 + tile).min(n);
                for r in r0..r_end {
                    let crow = &mut c[r * n..(r + 1) * n];
                    let arow = &a[r * n..(r + 1) * n];
                    for t in t0..t_end {
                        let av = arow[t];
                        let brow = &b[t * n..(t + 1) * n];
                        for col in c0..c_end {
                            crow[col] += av * brow[col];
                        }
                    }
                }
            }
        }
    }

    let sum = c
        .iter()
        .fold(0i32, |total, &value| total.wrapping_add(value as i32));
    println!("MATRIX_SIMD_OK n={n} sum={sum}");
}
