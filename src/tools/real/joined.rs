//! `rustc -OClinker=x` means `-O -C linker=x`. Taken apart like this, every option is checked as if
//! it had been written alone.

/// Options of one letter that take no value, so another one can follow right behind them.
fn alone(program: &str) -> &'static str {
    match program {
        "rustc" => "OgvVh",
        "cargo" => "vqrhV",
        // The others don't join them.
        _ => "",
    }
}

pub fn apart(program: &str, arguments: &[String]) -> Vec<String> {
    let mut all = Vec::new();
    for argument in arguments {
        let mut letters = argument.strip_prefix('-').unwrap_or_default();
        while let Some(rest) = letters.strip_prefix(|letter| alone(program).contains(letter)).filter(|rest| !rest.is_empty()) {
            all.push(format!("-{}", &letters[..1]));
            letters = rest;
        }
        all.push(if letters.is_empty() { argument.clone() } else { format!("-{letters}") });
    }
    all
}

#[cfg(test)]
mod tests {
    use super::apart;

    #[test]
    fn joined_options_are_taken_apart() {
        for (program, argument, wanted) in [
            ("rustc", "-OClinker=x", &["-O", "-Clinker=x"][..]),
            ("rustc", "-vgOC", &["-v", "-g", "-O", "-C"]),
            ("rustc", "-Oosecret", &["-O", "-osecret"]),
            ("rustc", "-O", &["-O"]),
            ("rustc", "-Copt-level=3", &["-Copt-level=3"]),
            ("rustc", "--version", &["--version"]),
            ("rustc", "good.rs", &["good.rs"]),
            ("rustc", "-", &["-"]),
            ("rustc", "", &[""]),
            ("rustc", "-Oå", &["-O", "-å"]),
            ("cargo", "-qZunstable", &["-q", "-Zunstable"]),
            ("gcc", "-O2", &["-O2"]),
            ("gcc", "-gdwarf", &["-gdwarf"]),
        ] {
            assert_eq!(apart(program, &[argument.to_owned()]), wanted, "{program} {argument}");
        }
    }
}
