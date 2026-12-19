pub(crate) fn matches_member_pattern(pattern: &str, relative: &str) -> bool {
    let pattern = pattern
        .trim()
        .trim_start_matches("./")
        .trim_end_matches('/');
    wildcard_match(pattern, relative)
}

pub(super) fn wildcard_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let mut dp = vec![vec![false; text.len() + 1]; pattern.len() + 1];
    dp[0][0] = true;
    for i in 0..pattern.len() {
        if pattern[i] == '*' {
            dp[i + 1][0] = dp[i][0];
        }
    }
    let mut i = 0;
    while i < pattern.len() {
        if pattern[i] == '*' {
            let double = i + 1 < pattern.len() && pattern[i + 1] == '*';
            if double {
                for j in 0..=text.len() {
                    if dp[i][j] {
                        dp[i + 2][j] = true;
                    }
                }
                for j in 1..=text.len() {
                    if dp[i + 2][j - 1] {
                        dp[i + 2][j] = true;
                    }
                }
                i += 2;
                continue;
            }
            for j in 0..=text.len() {
                if dp[i][j] {
                    dp[i + 1][j] = true;
                }
            }
            for j in 1..=text.len() {
                if dp[i + 1][j - 1] && text[j - 1] != '/' {
                    dp[i + 1][j] = true;
                }
            }
        } else if pattern[i] == '?' {
            for j in 1..=text.len() {
                if dp[i][j - 1] && text[j - 1] != '/' {
                    dp[i + 1][j] = true;
                }
            }
        } else {
            for j in 1..=text.len() {
                if dp[i][j - 1] && text[j - 1] == pattern[i] {
                    dp[i + 1][j] = true;
                }
            }
        }
        i += 1;
    }
    dp[pattern.len()][text.len()]
}
