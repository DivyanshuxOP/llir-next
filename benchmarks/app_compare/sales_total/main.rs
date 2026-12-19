fn main() {
    let input = std::fs::read_to_string("sales.txt").expect("read sales.txt");
    let mut total = 0_i32;
    for record in input.trim().split('\n') {
        let (units, cents) = record.split_once(',').expect("units,cents");
        total += units.parse::<i32>().unwrap() * cents.parse::<i32>().unwrap();
    }
    println!("cents={total}");
}
