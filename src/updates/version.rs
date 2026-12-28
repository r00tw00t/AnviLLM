//! Which of two versions is the newer one.

use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version([u32; 3]);

impl Version {
    /// Such as `v0.42.0` or `0.42`. Numbers only, so nothing else can get into the window.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let mut parts = text.strip_prefix(['v', 'V']).unwrap_or(text).split('.');
        let mut numbers = [parts.next()?.parse().ok()?, 0, 0];
        for number in &mut numbers[1..] {
            let Some(part) = parts.next() else { break };
            *number = part.parse().ok()?;
        }
        parts.next().is_none().then_some(Self(numbers))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        let [first, second, third] = self.0;
        write!(to, "{first}.{second}.{third}")
    }
}
