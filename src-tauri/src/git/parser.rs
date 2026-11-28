use crate::git::models::ParsedGitFile;

pub fn parse_git_status_line(line: &str) -> ParsedGitFile {
    let (x, y, body) = status_fields(line);
    let (path, original_path) = if x == 'R' || y == 'R' {
        body.split_once(" -> ")
            .map(|(original, path)| (path, Some(original)))
            .unwrap_or((body, None))
    } else {
        (body, None)
    };
    parsed_file(line.to_string(), x, y, path, original_path)
}

pub fn parse_git_status_z(output: &str) -> Vec<ParsedGitFile> {
    let mut files = Vec::new();
    let mut records = output.split_terminator('\0');
    while let Some(record) = records.next() {
        let (x, y, path) = status_fields(record);
        // Porcelain v1 -z lists the destination first, then the original path.
        let original_path = if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            records.next()
        } else {
            None
        };
        let raw = match original_path {
            Some(original) => format!("{record}\0{original}"),
            None => record.to_string(),
        };
        files.push(parsed_file(raw, x, y, path, original_path));
    }
    files
}

fn status_fields(record: &str) -> (char, char, &str) {
    let mut codes = record.chars();
    let x = codes.next().unwrap_or(' ');
    let y = codes.next().unwrap_or(' ');
    (x, y, record.get(3..).unwrap_or(""))
}

fn parsed_file(raw: String, x: char, y: char, path: &str, original_path: Option<&str>) -> ParsedGitFile {
    let untracked = (x, y) == ('?', '?');
    let unmerged = is_unmerged_status(x, y);
    let change_type = if untracked {
        "untracked"
    } else if unmerged {
        "updated-but-unmerged"
    } else if original_path.is_some() && (x == 'R' || y == 'R') {
        "renamed"
    } else {
        match if x != ' ' { x } else { y } {
            'M' => "modified",
            'A' => "added",
            'D' => "deleted",
            'R' => "renamed",
            'C' => "copied",
            'U' => "updated-but-unmerged",
            _ => "unknown",
        }
    };

    ParsedGitFile {
        raw,
        x: x.to_string(),
        y: y.to_string(),
        path: path.to_string(),
        original_path: original_path.map(str::to_string),
        change_type: change_type.to_string(),
        staged: !untracked && !unmerged && x != ' ',
        unstaged: unmerged || y != ' ',
    }
}

fn is_unmerged_status(x: char, y: char) -> bool {
    matches!(
        (x, y),
        ('D', 'D') | ('A', 'U') | ('U', 'D') | ('U', 'A') | ('D', 'U') | ('A', 'A') | ('U', 'U')
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_unmerged_porcelain_statuses_as_conflicted() {
        for status in ["DD", "AU", "UD", "UA", "DU", "AA", "UU"] {
            let parsed = parse_git_status_line(&format!("{} src/main.ts", status));

            assert_eq!(parsed.change_type, "updated-but-unmerged");
            assert!(!parsed.staged);
            assert!(parsed.unstaged);
        }
    }
}
