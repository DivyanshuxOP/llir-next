fn main() {
    let input = std::fs::read_to_string("words.txt").expect("read words.txt");
    let words = input.split_ascii_whitespace().count();
    println!("bytes={} words={words}", input.len());
}
