fn main() {
    let input = std::fs::read_to_string("phrase.txt").expect("read phrase.txt");
    let mut first = true;
    for word in input.split_ascii_whitespace().rev() {
        if !first {
            print!(" ");
        }
        print!("{word}");
        first = false;
    }
    println!();
}
