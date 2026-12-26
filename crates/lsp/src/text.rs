pub(super) fn line_index(text: &str, offset: usize) -> (usize, usize) {
    let mut line = 0usize;
    let mut character = 0usize;
    for (index, ch) in text.char_indices() {
        if index >= offset {
            break;
        }
        if ch == '\n' {
            line += 1;
            character = 0;
        } else if ch != '\r' {
            character += ch.len_utf16();
        }
    }
    (line, character)
}

pub(super) fn position_to_offset(text: &str, target_line: usize, target_character: usize) -> usize {
    let mut line = 0usize;
    let mut character = 0usize;
    for (index, ch) in text.char_indices() {
        if line == target_line && character >= target_character {
            return index;
        }
        if ch == '\n' {
            if line == target_line {
                return index;
            }
            line += 1;
            character = 0;
        } else if ch != '\r' {
            character += ch.len_utf16();
        }
    }
    text.len()
}
