//! Lines that begin and end a block of code in Markdown: at least three backticks or tildes.

pub struct Fence {
    sign: char,
    length: usize,
}

impl Fence {
    /// The fence that begins on this line, and the name of the language after it.
    pub fn opens(line: &str) -> Option<(Self, &str)> {
        if too_indented(line) {
            return None;
        }
        let line = line.trim();
        let sign = line.chars().next().filter(|sign| ['`', '~'].contains(sign))?;
        let language = line.trim_start_matches(sign);
        let length = line.len() - language.len();
        // With more backticks on the line it is code inside a sentence, such as ```ls``` alone.
        let inside = sign == '`' && language.contains('`');
        (length >= 3 && !inside).then(|| (Self { sign, length }, language.trim()))
    }

    /// The line that ends the block.
    pub fn end(&self) -> String {
        self.sign.to_string().repeat(self.length)
    }

    /// At least as long as the one that began the block, and nothing after it.
    pub fn closes(&self, line: &str) -> bool {
        if too_indented(line) {
            return false;
        }
        let line = line.trim();
        line.len() >= self.length && line.chars().all(|letter| letter == self.sign)
    }

    /// Four spaces or a tab at the start make a line an indented block of code.
    pub fn indented(line: &str) -> bool {
        too_indented(line)
    }
}

/// Four spaces or a tab at the start make a line an indented block of code.
pub fn unindented(line: &str, indent: usize) -> &str {
    let spaces = line.bytes().take_while(|&byte| byte == b' ').count();
    if spaces >= indent {
        &line[indent..]
    } else {
        line
    }
}

/// A fence may stand at most three spaces in; more makes it an indented block of code.
fn too_indented(line: &str) -> bool {
    let spaces = line.bytes().take_while(|&byte| byte == b' ').count();
    spaces > 3 || line[spaces..].starts_with('\t')
}

#[cfg(test)]
mod tests {
    use super::Fence;

    #[test]
    fn a_fence_ends_with_its_own_kind() {
        let (fence, language) = Fence::opens("  ````md \n").unwrap();
        assert_eq!(language, "md");
        assert!(fence.closes("````") && fence.closes(" ````` \n"));
        assert!(!fence.closes("```") && !fence.closes("````md") && !fence.closes("~~~~") && !fence.closes(""));
        assert!(Fence::opens("~~~ a`b").is_some_and(|(fence, _)| fence.closes("~~~")));
        for line in ["```ls -la```", "``", "`a`", "text ```", ""] {
            assert!(Fence::opens(line).is_none(), "{line}");
        }
        assert!(Fence::opens("    ```").is_none() && !fence.closes("    ````") && !fence.closes("\t````"));
        assert!(Fence::opens("   ```").is_some() && fence.closes("   ````"), "up to three spaces counts");
    }
}
