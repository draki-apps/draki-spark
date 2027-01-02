pub(crate) fn tokenize(input: &str) -> Vec<String> {
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if !is_word_char(chars[index].1) {
            index += 1;
            continue;
        }
        let start = chars[index].0;
        let mut end = index + 1;
        while end < chars.len() && is_word_char(chars[end].1) {
            let prev = chars[end - 1].1;
            let curr = chars[end].1;
            let next = chars.get(end + 1).map(|pair| pair.1);
            if splits_before(prev, curr, next) {
                break;
            }
            end += 1;
        }
        let end_byte = chars.get(end).map(|pair| pair.0).unwrap_or(input.len());
        let token: String = input[start..end_byte]
            .chars()
            .flat_map(char::to_lowercase)
            .collect();
        if !token.is_empty() {
            tokens.push(token);
        }
        index = end;
    }
    tokens
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric()
}

fn splits_before(prev: char, curr: char, next: Option<char>) -> bool {
    let non_upper_to_upper = !prev.is_uppercase() && curr.is_uppercase();
    let acronym_to_word = prev.is_uppercase()
        && curr.is_uppercase()
        && next.is_some_and(|ch| is_word_char(ch) && ch.is_lowercase());
    non_upper_to_upper || acronym_to_word
}
