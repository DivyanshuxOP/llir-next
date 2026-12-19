fn main() {
    let distance: i32 = std::env::args().nth(1).unwrap().parse().unwrap();
    let whole = distance * 1000 / 1609;
    println!("whole_miles={whole}");
}
