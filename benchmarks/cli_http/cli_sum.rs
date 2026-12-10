fn main() {
    let mut acc: i64 = 0;
    for i in 0..10_000_i64 {
        acc = acc.wrapping_add(i * 3 + 1);
    }
    println!("{acc}");
}
