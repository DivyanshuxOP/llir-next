fn main() {
    let mut total = 0;
    for mut x in 1..10_000 {
        while x > 1 {
            x = if x % 2 == 0 { x / 2 } else { 3 * x + 1 };
            total += 1;
        }
    }
    println!("steps={total}");
}
